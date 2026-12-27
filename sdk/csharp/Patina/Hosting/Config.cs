// Turns the settings of plugins into the values of config.toml and back. The server reads and writes the file.
using System.ComponentModel;
using System.Diagnostics.CodeAnalysis;
using System.Globalization;
using System.Numerics;

namespace Patina.Hosting;

/// <summary>Says what is wrong in <c>config.toml</c>.</summary>
internal sealed class ConfigException(string message) : Exception(message);

/// <summary>A value of a settings file, like the one in crates/sl-plugins/src/wasm.rs.</summary>
internal abstract record Value
{
    public sealed record Bool(bool Is) : Value;
    public sealed record Int(long Is) : Value;
    public sealed record Float(double Is) : Value;
    public sealed record Text(string Is) : Value;
    public sealed record List(List<Value> Values) : Value;
    public sealed record Table(List<Entry> Entries) : Value;

    public static Value Read(ref Reader r) => r.UInt() switch
    {
        0 => new Bool(r.Bool()),
        1 => new Int(r.Long()),
        2 => new Float(r.Double()),
        3 => new Text(r.Text()),
        4 => new List(r.List(static (ref Reader r) => Read(ref r))),
        _ => new Table(r.List(static (ref Reader r) => Entry.Read(ref r))),
    };
    public void Write(Writer w)
    {
        switch (this)
        {
            case Bool v: w.UInt(0); w.Bool(v.Is); break;
            case Int v: w.UInt(1); w.Long(v.Is); break;
            case Float v: w.UInt(2); w.Double(v.Is); break;
            case Text v: w.UInt(3); w.Text(v.Is); break;
            case List v:
                w.UInt(4);
                w.UInt((uint)v.Values.Count);
                foreach (var value in v.Values) value.Write(w);
                break;
            case Table v:
                w.UInt(5);
                Entry.Write(w, v.Entries);
                break;
        }
    }
    // Sealed, or every kind would get one of its own.
    public sealed override string ToString() => this switch
    {
        Bool v => v.Is ? "true" : "false",
        Int v => v.Is.ToString(CultureInfo.InvariantCulture),
        Float v => v.Is.ToString(CultureInfo.InvariantCulture),
        Text v => $"\"{v.Is}\"",
        List => "a list",
        _ => "a table",
    };
}
internal sealed record Entry(string Key, string? Comment, Value Value)
{
    public static Entry Read(ref Reader r) => new(r.Text(), r.Bool() ? r.Text() : null, Value.Read(ref r));
    public static void Write(Writer w, List<Entry> entries)
    {
        w.UInt((uint)entries.Count);
        foreach (var (key, comment, value) in entries)
        {
            w.Text(key);
            w.Bool(comment is not null);
            if (comment is not null) w.Text(comment);
            value.Write(w);
        }
    }
}

internal static class ConfigFile
{
    // loader::load_config(Vec<Entry>,)Result<Vec<Entry>,String>
    internal const uint LoadConfig = 0xb59df342;

    /// <summary>Writes the file if there is none, and changes the settings to what it says.</summary>
    public static T Load<T>(Converter<T> converter, T settings) where T : class
    {
        var w = Wire.Args();
        Entry.Write(w, converter.Write(settings) is Value.Table table ? table.Entries : []);
        var r = Wire.Ask(LoadConfig, w);
        if (r.UInt() != 0) throw new ConfigException(r.Text());
        return converter.Read(new Value.Table(r.List(static (ref Reader r) => Entry.Read(ref r))), settings, "");
    }
}

/// <summary>Knows how a type looks in a settings file.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public abstract class Converter<T>
{
    private protected Converter() { }
    /// <summary>Null leaves the key out.</summary>
    internal abstract Value? Write(T value);
    /// <summary><paramref name="old"/> is what it was before, for tables that do not name everything.</summary>
    internal abstract T Read(Value value, T? old, string path);
    private protected static ConfigException Wrong(string path, string needs, Value value) =>
        new($"config.toml: {path} must be {needs}, not {value}");
}

/// <summary>A property of a class with settings.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public abstract class Field<T>
{
    private protected Field() { }
    internal abstract string Key { get; }
    internal abstract Entry? Write(T target);
    internal abstract void Read(ref T target, Value value, string path);
}
[EditorBrowsable(EditorBrowsableState.Never)]
public delegate void Setter<T, V>(ref T target, V value);

/// <summary>The types settings can have.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class Converters
{
    public static Converter<bool> Bool { get; } = new BoolConverter();
    public static Converter<string> Text { get; } = new TextConverter();
    public static Converter<Color> Color { get; } = new ColorConverter();
    public static Converter<Vector2> Vector2 { get; } = new FloatsConverter<Vector2>(2, "x and y", static v => [v.X, v.Y], static v => new(v));
    public static Converter<Vector3> Vector3 { get; } = new FloatsConverter<Vector3>(3, "x, y and z", static v => [v.X, v.Y, v.Z], static v => new(v));
    public static Converter<T> Integer<T>() where T : struct, IBinaryInteger<T>, IMinMaxValue<T> => new IntegerConverter<T>();
    public static Converter<T> Real<T>() where T : struct, IFloatingPoint<T> => new RealConverter<T>();
    public static Converter<T> Enum<T>() where T : struct, Enum => new EnumConverter<T>();
    public static Converter<T?> Nullable<T>(Converter<T> inner) where T : struct => new NullableConverter<T>(inner);
    public static Converter<List<T>> List<T>(Converter<T> item) => new ListConverter<List<T>, T>(item, static l => l);
    public static Converter<T[]> Array<T>(Converter<T> item) => new ListConverter<T[], T>(item, static l => [.. l]);
    public static Converter<HashSet<T>> Set<T>(Converter<T> item) => new ListConverter<HashSet<T>, T>(item, static l => [.. l]);
    public static Converter<Dictionary<K, V>> Map<K, V>(Converter<K> key, Converter<V> value) where K : notnull => new MapConverter<K, V>(key, value);
    public static Converter<T> Object<T>(Func<T> create, Func<Field<T>[]> fields) => new ObjectConverter<T>(create, fields);
    public static Field<T> Field<T, V>(string key, string? comment, Converter<V> converter, Func<T, V> get, Setter<T, V> set) =>
        new Field<T, V>(key, comment, converter, get, set);

    private sealed class BoolConverter : Converter<bool>
    {
        internal override Value Write(bool value) => new Value.Bool(value);
        internal override bool Read(Value value, bool old, string path) =>
            value is Value.Bool v ? v.Is : throw Wrong(path, "true or false", value);
    }
    private sealed class TextConverter : Converter<string>
    {
        internal override Value? Write(string value) => value is null ? null : new Value.Text(value);
        internal override string Read(Value value, string? old, string path) =>
            value is Value.Text v ? v.Is : throw Wrong(path, "a text in quotes", value);
    }
    private sealed class ColorConverter : Converter<Color>
    {
        internal override Value Write(Color value) => new Value.Text(value.ToHex());
        internal override Color Read(Value value, Color old, string path) =>
            value is Value.Text v && Patina.Color.TryParse(v.Is, out var color) ? color : throw Wrong(path, "a colour like \"#ff8800\"", value);
    }
    private sealed class FloatsConverter<T>(int count, string names, Func<T, float[]> split, Func<float[], T> join) : Converter<T>
    {
        private static readonly Converter<float[]> floats = Array(Real<float>());
        internal override Value? Write(T value) => floats.Write(split(value));
        internal override T Read(Value value, T? old, string path)
        {
            if (value is not Value.List list || list.Values.Count != count) throw Wrong(path, $"a list of {names}", value);
            return join(floats.Read(value, null, path));
        }
    }
    private sealed class IntegerConverter<T> : Converter<T> where T : struct, IBinaryInteger<T>, IMinMaxValue<T>
    {
        internal override Value Write(T value) => new Value.Int(long.CreateSaturating(value));
        internal override T Read(Value value, T old, string path)
        {
            if (value is not Value.Int v) throw Wrong(path, "a whole number", value);
            var number = T.CreateSaturating(v.Is);
            return long.CreateSaturating(number) == v.Is ? number : throw Wrong(path, $"from {T.MinValue} to {T.MaxValue}", value);
        }
    }
    private sealed class RealConverter<T> : Converter<T> where T : struct, IFloatingPoint<T>
    {
        // By way of the text, so that 0.1 does not become 0.10000000149.
        internal override Value Write(T value) =>
            new Value.Float(double.Parse(value.ToString(null, CultureInfo.InvariantCulture), CultureInfo.InvariantCulture));
        internal override T Read(Value value, T old, string path) => value switch
        {
            Value.Float v => T.CreateSaturating(v.Is),
            Value.Int v => T.CreateSaturating(v.Is),
            _ => throw Wrong(path, "a number", value),
        };
    }
    private sealed class EnumConverter<T> : Converter<T> where T : struct, Enum
    {
        internal override Value Write(T value) => new Value.Text(value.ToString());
        internal override T Read(Value value, T old, string path)
        {
            var name = typeof(T).Name;
            if (value is not Value.Text v) throw Wrong(path, $"the name of a {name}", value);
            // Numbers are names of nothing.
            var known = System.Enum.TryParse<T>(v.Is, true, out var found) && !char.IsDigit(found.ToString()[^1]) | System.Enum.IsDefined(found);
            return known ? found : throw new ConfigException($"config.toml: {path}: there is no {name} called {value}");
        }
    }
    private sealed class NullableConverter<T>(Converter<T> inner) : Converter<T?> where T : struct
    {
        internal override Value? Write(T? value) => value is { } v ? inner.Write(v) : null;
        internal override T? Read(Value value, T? old, string path) => inner.Read(value, old.GetValueOrDefault(), path);
    }
    private sealed class ListConverter<L, T>(Converter<T> item, Func<List<T>, L> make) : Converter<L> where L : IEnumerable<T>
    {
        internal override Value? Write(L value) =>
            value is null ? null : new Value.List([.. value.Select(item.Write).OfType<Value>()]);
        internal override L Read(Value value, L? old, string path)
        {
            if (value is not Value.List list) throw Wrong(path, "a list", value);
            return make([.. list.Values.Select((v, i) => item.Read(v, default, $"{path}[{i}]"))]);
        }
    }
    private sealed class MapConverter<K, V>(Converter<K> keys, Converter<V> values) : Converter<Dictionary<K, V>> where K : notnull
    {
        internal override Value? Write(Dictionary<K, V> value)
        {
            if (value is null) return null;
            var entries = new List<Entry>();
            foreach (var (key, v) in value)
            {
                var name = keys.Write(key) switch { Value.Text t => t.Is, { } other => other.ToString(), null => "" };
                if (values.Write(v) is { } written) entries.Add(new(name, null, written));
            }
            return new Value.Table(entries);
        }
        internal override Dictionary<K, V> Read(Value value, Dictionary<K, V>? old, string path)
        {
            if (value is not Value.Table table) throw Wrong(path, "a table", value);
            var map = new Dictionary<K, V>();
            foreach (var (name, _, v) in table.Entries)
            {
                // Keys are always texts in the file.
                Value text = keys is TextConverter || !long.TryParse(name, CultureInfo.InvariantCulture, out var number)
                    ? new Value.Text(name) : new Value.Int(number);
                map[keys.Read(text, default, $"the key {name} of {path}")] = values.Read(v, default, $"{path}.{name}");
            }
            return map;
        }
    }
    private sealed class ObjectConverter<T>(Func<T> create, Func<Field<T>[]> fields) : Converter<T>
    {
        // Not before it is needed: a class can have itself in a list.
        private readonly Lazy<Field<T>[]> fields = new(fields);
        internal override Value? Write(T value) =>
            value is null ? null : new Value.Table([.. fields.Value.Select(f => f.Write(value)).OfType<Entry>()]);
        internal override T Read(Value value, T? old, string path)
        {
            if (value is not Value.Table table) throw Wrong(path, "a table", value);
            var target = old is null || typeof(T).IsValueType && EqualityComparer<T>.Default.Equals(old, default) ? create() : old;
            foreach (var (key, _, v) in table.Entries)
            {
                var name = path.Length == 0 ? key : $"{path}.{key}";
                if (System.Array.Find(fields.Value, f => f.Key == key) is { } field) field.Read(ref target, v, name);
                else Log.Warn($"config.toml: there is no setting called {name}");
            }
            return target;
        }
    }
}
internal sealed class Field<T, V>(string key, string? comment, Converter<V> converter, Func<T, V> get, Setter<T, V> set) : Field<T>
{
    internal override string Key => key;
    internal override Entry? Write(T target) => converter.Write(get(target)) is { } value ? new(key, comment, value) : null;
    internal override void Read(ref T target, Value value, string path) => set(ref target, converter.Read(value, get(target), path));
}
