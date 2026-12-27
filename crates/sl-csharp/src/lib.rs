//! Writes the C# side of the plugin API from the declarations of `sl-plugin`, so that both can
//! only change together. What is not data, like timers and commands, is written by hand next to
//! the generated files in `sdk/csharp/RustSL`.
pub mod model;

use model::*;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

const HEADER: &str = "// Written by `cargo run -p sl-csharp`. Do not change it by hand.
#nullable enable
using System;
using System.Collections.Generic;
using System.Numerics;

";
/// Names that would mean nothing with the usual rules.
const SETTERS: &[(&str, &str, &str)] =
    &[("Player", "allow_noclip", "can_noclip"), ("Player", "allow_spectators", "can_be_spectated")];
/// Names for the values of variants that have none, or the one of another variant.
const VALUES: &[(&str, &str, &[&str])] =
    &[("SettingAnswer", "Slider", &["value", "dragging"]), ("SettingKind", "Button", &["label", "hold"])];
/// Defaults that are not zero, empty or marked in the enum.
const DEFAULTS: &[(&str, &str, &str)] = &[
    ("Light", "color", "Color.White"),
    ("Light", "intensity", "1"),
    ("Light", "range", "10"),
    ("Light", "spot_angle", "30"),
];

/// Arguments that can be left out at the end of a call.
const OPTIONAL: &[(&str, &str)] = &[
    ("by", "null"),
    ("chime", "true"),
    ("clear_previous", "false"),
    ("ignore", "null"),
    ("lasting", "false"),
    ("need_all", "false"),
    ("owner", "null"),
    ("persistent", "false"),
    ("players", "null"),
    ("subtitles", "null"),
    ("success", "true"),
];

/// `is_open` becomes `IsOpen`.
fn pascal(name: &str) -> String {
    let upper = name.chars().any(char::is_lowercase);
    let part = |p: &str| {
        let mut letters = p.chars();
        let first = letters.next().map(|c| c.to_ascii_uppercase());
        let rest = letters.as_str();
        first.into_iter().chain(if upper { rest.to_string() } else { rest.to_lowercase() }.chars()).collect::<String>()
    };
    name.split('_').map(part).collect()
}
fn camel(name: &str) -> String {
    let name = pascal(name);
    let name = name[..1].to_lowercase() + &name[1..];
    let reserved = ["base", "event", "fixed", "in", "is", "lock", "object", "out", "params", "ref", "string", "throw"];
    if reserved.contains(&name.as_str()) { format!("@{name}") } else { name }
}

struct Writer {
    kinds: BTreeMap<String, Kind>,
    defaults: HashMap<String, String>,
    /// The C# names of calls, by `Player::is_open`.
    paths: HashMap<String, String>,
    /// Inside of a union, whose variants can have the names of other types.
    qualified: bool,
    out: String,
}
impl Writer {
    fn named(&self, name: &str) -> String {
        match name {
            "Vec3" => "Vector3".into(),
            "Quat" => "Quaternion".into(),
            name if self.qualified => format!("RustSL.{name}"),
            name => name.into(),
        }
    }
    fn ty(&self, ty: &Ty) -> String {
        match ty {
            Ty::Bool => "bool".into(),
            // Nobody wants to cast in every loop.
            Ty::U8 | Ty::U16 | Ty::U32 | Ty::I16 | Ty::I32 => "int".into(),
            Ty::U64 | Ty::I64 => "long".into(),
            Ty::F32 => "float".into(),
            Ty::F64 => "double".into(),
            Ty::Text => "string".into(),
            Ty::Bytes => "byte[]".into(),
            Ty::Option(t) => format!("{}?", self.ty(t)),
            Ty::List(t) => format!("List<{}>", self.ty(t)),
            Ty::Tuple(t) => format!("({})", t.iter().map(|t| self.ty(t)).collect::<Vec<_>>().join(", ")),
            Ty::Floats(2) => "Vector2".into(),
            Ty::Floats(n) => panic!("{n} floats"),
            Ty::Named(name) => self.named(name),
        }
    }
    fn arg_ty(&self, ty: &Ty) -> String {
        match ty {
            Ty::List(t) => format!("IReadOnlyList<{}>", self.ty(t)),
            Ty::Option(t) => format!("{}?", self.arg_ty(t)),
            _ => self.ty(ty),
        }
    }
    fn kind(&self, name: &str) -> &Kind {
        self.kinds.get(name).unwrap_or_else(|| panic!("{name} is not declared"))
    }
    /// The expression that takes a value from the reader `r`.
    fn read(&self, ty: &Ty) -> String {
        match ty {
            Ty::Bool => "r.Bool()".into(),
            Ty::U8 => "(int)r.Byte()".into(),
            Ty::U16 | Ty::U32 => "(int)r.UInt()".into(),
            Ty::U64 => "(long)r.ULong()".into(),
            Ty::I16 | Ty::I32 => "r.Int()".into(),
            Ty::I64 => "r.Long()".into(),
            Ty::F32 => "r.Float()".into(),
            Ty::F64 => "r.Double()".into(),
            Ty::Text => "r.Text()".into(),
            Ty::Bytes => "r.Bytes()".into(),
            Ty::Option(t) => format!("(r.Bool() ? {} : ({}?)null)", self.read(t), self.ty(t)),
            Ty::List(t) => format!("r.List(static (ref Reader r) => {})", self.read(t)),
            Ty::Tuple(t) => format!("({})", t.iter().map(|t| self.read(t)).collect::<Vec<_>>().join(", ")),
            Ty::Floats(_) => "r.Vector2()".into(),
            Ty::Named(name) => {
                let cs = self.named(name);
                match self.kind(name) {
                    Kind::Handle => format!("new {cs}(r.UInt())"),
                    Kind::Enum(0) => format!("({cs})r.UInt()"),
                    Kind::Enum(first) => format!("({cs})((int)r.UInt() + {first})").replace("+ -", "- "),
                    Kind::Flags(ty) => format!("({cs}){}", self.read(ty).replace("(int)", "")),
                    Kind::Object => format!("{cs}.Read(ref r)"),
                    Kind::Math => format!("r.{}()", self.named(name).trim_start_matches("RustSL.")),
                }
            }
        }
    }
    /// The statements that give a value to the writer `w`.
    fn write(&self, ty: &Ty, e: &str, depth: usize) -> String {
        let v = format!("v{depth}");
        match ty {
            Ty::Bool => format!("w.Bool({e});"),
            Ty::U8 => format!("w.Byte((byte)Math.Clamp({e}, 0, 0xff));"),
            Ty::U16 => format!("w.UInt((uint)Math.Clamp({e}, 0, 0xffff));"),
            Ty::U32 => format!("w.UInt((uint){e});"),
            Ty::U64 => format!("w.ULong((ulong){e});"),
            Ty::I16 => format!("w.Int(Math.Clamp({e}, short.MinValue, short.MaxValue));"),
            Ty::I32 => format!("w.Int({e});"),
            Ty::I64 => format!("w.Long({e});"),
            Ty::F32 => format!("w.Float({e});"),
            Ty::F64 => format!("w.Double({e});"),
            Ty::Text => format!("w.Text({e});"),
            Ty::Bytes => format!("w.Bytes({e});"),
            Ty::Option(t) => {
                let some = self.write(t, &v, depth + 1);
                // The braces keep the variable from the next statement.
                format!("{{ if ({e} is {{ }} {v}) {{ w.Bool(true); {some} }} else {{ w.Bool(false); }} }}")
            }
            Ty::List(t) => {
                let each = self.write(t, &v, depth + 1);
                format!("w.UInt((uint){e}.Count); foreach (var {v} in {e}) {{ {each} }}")
            }
            Ty::Tuple(t) => {
                let part = |(i, t)| self.write(t, &format!("{e}.Item{}", i + 1), depth + 1);
                t.iter().enumerate().map(part).collect::<Vec<_>>().join(" ")
            }
            Ty::Floats(_) => format!("w.Vector2({e});"),
            Ty::Named(name) => match self.kind(name) {
                Kind::Handle => format!("w.UInt({e}.Id);"),
                Kind::Enum(0) => format!("w.UInt((uint){e});"),
                Kind::Enum(first) => format!("w.UInt((uint)((int){e} - {first}));").replace("- -", "+ "),
                Kind::Flags(Ty::U8) => format!("w.Byte((byte){e});"),
                Kind::Flags(_) => format!("w.UInt((uint){e});"),
                Kind::Object => format!("{e}.Write(w);"),
                Kind::Math => format!("w.{}({e});", self.named(name).trim_start_matches("RustSL.")),
            },
        }
    }
    /// What a property holds before somebody sets it, if it is not the zero of its type.
    fn initial(&self, owner: &str, field: &Field) -> Option<String> {
        if let Some((_, _, value)) = DEFAULTS.iter().find(|d| d.0 == owner && d.1 == field.name) {
            return Some(value.to_string());
        }
        match &field.ty {
            Ty::Text => Some("\"\"".into()),
            Ty::List(_) | Ty::Bytes => Some("[]".into()),
            Ty::Named(name) => match self.kind(name) {
                Kind::Object | Kind::Handle => Some("null!".into()),
                _ => self.defaults.get(name).map(|d| format!("{}.{d}", self.named(name))),
            },
            _ => None,
        }
    }

    /// A documentation comment. `names` turns the names of fields and arguments into C#.
    fn docs(&mut self, indent: &str, docs: &[String], names: &dyn Fn(&str) -> Option<String>) {
        if docs.is_empty() {
            return;
        }
        let text = docs.join(" ").replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let mut out = String::new();
        let mut parts = text.split('`');
        out += parts.next().unwrap_or_default();
        while let (Some(code), after) = (parts.next(), parts.next().unwrap_or_default()) {
            let link = out.ends_with('[') && after.starts_with(']');
            if link {
                out.pop();
            }
            let mut after = if link { &after[1..] } else { after };
            if link && after.starts_with('(') {
                after = after.split_once(')').map_or("", |a| a.1);
            }
            let code = match code {
                "None" => "null".to_string(),
                _ if code.contains("::") => self.paths.get(code).cloned().unwrap_or_else(|| {
                    code.split("::").map(pascal).collect::<Vec<_>>().join(".")
                }),
                _ => {
                    let mut parts = code.split('.');
                    match names(parts.next().unwrap_or_default()) {
                        Some(first) => std::iter::once(first).chain(parts.map(pascal)).collect::<Vec<_>>().join("."),
                        None => code.into(),
                    }
                }
            };
            let _ = write!(out, "<c>{code}</c>{after}");
        }
        let _ = writeln!(self.out, "{indent}/// <summary>{}</summary>", out.trim());
    }

    fn enumeration(&mut self, e: &Enum) {
        self.docs("", &e.docs, &|_| None);
        let _ = writeln!(self.out, "public enum {}\n{{", e.name);
        for (i, v) in e.variants.iter().enumerate() {
            self.docs("    ", &v.docs, &|_| None);
            let first = if i == 0 && e.first != 0 { format!(" = {}", e.first) } else { String::new() };
            let _ = writeln!(self.out, "    {}{first},", v.name);
        }
        self.out += "}\n\n";
    }
    fn flags(&mut self, f: &Flags) {
        self.docs("", &f.docs, &|_| None);
        let _ = writeln!(self.out, "[Flags]\npublic enum {} : {}\n{{\n    None = 0,", f.name, match f.ty {
            Ty::U8 => "byte",
            Ty::U16 => "ushort",
            _ => "uint",
        });
        for (name, value, docs) in &f.values {
            self.docs("    ", docs, &|_| None);
            let _ = writeln!(self.out, "    {} = {value},", pascal(name));
        }
        self.out += "}\n\n";
    }
    fn structure(&mut self, s: &Struct) {
        let names: HashMap<_, _> = s.fields.iter().map(|f| (f.name.clone(), pascal(&f.name))).collect();
        self.docs("", &s.docs, &|n| names.get(n).cloned());
        let _ = writeln!(self.out, "public sealed partial record {}\n{{", s.name);
        for f in &s.fields {
            self.docs("    ", &f.docs, &|n| names.get(n).cloned());
            let initial = self.initial(&s.name, f).map(|i| format!(" = {i};")).unwrap_or_default();
            let _ = writeln!(self.out, "    public {} {} {{ get; set; }}{initial}", self.ty(&f.ty), pascal(&f.name));
        }
        let _ = writeln!(self.out, "    internal static {} Read(ref Reader r) => new()\n    {{", s.name);
        for f in &s.fields {
            let _ = writeln!(self.out, "        {} = {},", pascal(&f.name), self.read(&f.ty));
        }
        self.out += "    };\n    internal void Write(Writer w)\n    {\n";
        for f in &s.fields {
            let _ = writeln!(self.out, "        {}", self.write(&f.ty, &pascal(&f.name), 0));
        }
        self.out += "    }\n}\n\n";
    }
    fn union(&mut self, e: &Enum) {
        self.qualified = true;
        self.docs("", &e.docs, &|_| None);
        let name = &e.name;
        let _ = writeln!(self.out, "public abstract partial record {name}\n{{\n    private {name}() {{ }}");
        self.out += "    internal abstract void Write(Writer w);\n";
        let names = |v: &Variant| -> Vec<String> {
            let given = VALUES.iter().find(|t| t.0 == e.name && t.1 == v.name).map(|t| t.2);
            let name = |(i, f): (usize, &Field)| match given {
                Some(names) => pascal(names[i]),
                None if f.name.is_empty() && v.fields.len() == 1 => "Value".into(),
                None if f.name.is_empty() => panic!("{}::{} needs names", e.name, v.name),
                // A member cannot have the name of its class.
                None if pascal(&f.name) == v.name => "Value".into(),
                None if e.variants.iter().any(|v| pascal(&f.name) == v.name) => panic!("{}::{} needs names", e.name, v.name),
                None => pascal(&f.name),
            };
            v.fields.iter().enumerate().map(name).collect()
        };
        let _ = writeln!(self.out, "    internal static {name} Read(ref Reader r) => r.UInt() switch\n    {{");
        for (i, v) in e.variants.iter().enumerate().filter(|(i, _)| *i != e.default) {
            let values: Vec<_> = v.fields.iter().map(|f| self.read(&f.ty)).collect();
            let _ = writeln!(self.out, "        {i} => new {}({}),", v.name, values.join(", "));
        }
        let v = &e.variants[e.default];
        let values: Vec<_> = v.fields.iter().map(|f| self.read(&f.ty)).collect();
        let _ = writeln!(self.out, "        _ => new {}({}),\n    }};", v.name, values.join(", "));
        for (i, v) in e.variants.iter().enumerate() {
            let names = names(v);
            let known: HashMap<_, _> = v.fields.iter().map(|f| f.name.clone()).zip(names.iter().cloned()).collect();
            self.docs("    ", &v.docs, &|n| known.get(n).cloned());
            let values = v.fields.iter().zip(&names).map(|(f, n)| format!("{} {n}", self.ty(&f.ty)));
            let values = if names.is_empty() { String::new() } else { format!("({})", values.collect::<Vec<_>>().join(", ")) };
            let writes = v.fields.iter().zip(&names).map(|(f, n)| format!(" {}", self.write(&f.ty, n, 0)));
            let writes: String = writes.collect();
            let _ = writeln!(self.out, "    public sealed record {}{values} : {name}\n    {{", v.name);
            let _ = writeln!(self.out, "        internal override void Write(Writer w) {{ w.UInt({i});{writes} }}\n    }}");
        }
        self.out += "}\n\n";
        self.qualified = false;
    }

    fn group(&mut self, group: &Group, handle: bool) {
        let owner = pascal(&group.name);
        self.docs("", &group.docs, &|_| None);
        if handle {
            let _ = writeln!(self.out, "public sealed partial class {owner} : Handle\n{{");
            let _ = writeln!(self.out, "    internal {owner}(uint id) : base(id) {{ }}");
        } else {
            let _ = writeln!(self.out, "public static partial class {owner}\n{{");
        }
        let stat = if handle { "" } else { "static " };
        let id = if handle { "w.UInt(Id); " } else { "" };
        for member in members(group) {
            let call = member.get.or(member.set).unwrap();
            let docs: Vec<String> = [member.get, member.set].into_iter().flatten().flat_map(|c| c.docs.clone()).collect();
            let names: HashMap<_, _> = call.args.iter().map(|a| (a.name.clone(), camel(&a.name))).collect();
            self.docs("    ", &docs, &|n| names.get(n).cloned());
            let access = if call.hidden { "internal" } else { "public" };
            assert_ne!(member.name, owner, "a member cannot have the name of its class");
            let send = |s: &Self, c: &Call| {
                let mut text = format!("var w = Wire.Args(); {id}");
                for a in &c.args {
                    let name = if member.property { "value".into() } else { camel(&a.name) };
                    text += &format!("{} ", s.write(&a.ty, &name, 0));
                }
                match &c.answer {
                    Some(ty) => format!("{text}var r = Wire.Ask(0x{:08x}, w); return {};", c.id, s.read(ty)),
                    None => format!("{text}Wire.Tell(0x{:08x}, w);", c.id),
                }
            };
            if member.property {
                let ty = self.ty(call.answer.as_ref().unwrap());
                let _ = writeln!(self.out, "    {access} {stat}{ty} {}\n    {{", member.name);
                let _ = writeln!(self.out, "        get {{ {} }}", send(self, member.get.unwrap()));
                if let Some(set) = member.set {
                    let _ = writeln!(self.out, "        set {{ {} }}", send(self, set));
                }
                self.out += "    }\n";
            } else {
                let ty = call.answer.as_ref().map_or("void".into(), |t| self.ty(t));
                let optional = |a: &Field| {
                    let fits = matches!(a.ty, Ty::Bool | Ty::Option(_));
                    OPTIONAL.iter().find(|o| fits && o.0 == a.name).map(|o| format!(" = {}", o.1))
                };
                let first = call.args.iter().rposition(|a| optional(a).is_none()).map_or(0, |i| i + 1);
                let args = call.args.iter().enumerate().map(|(i, a)| {
                    let default = optional(a).filter(|_| i >= first).unwrap_or_default();
                    format!("{} {}{default}", self.arg_ty(&a.ty), camel(&a.name))
                });
                let args = args.collect::<Vec<_>>().join(", ");
                let _ = writeln!(self.out, "    {access} {stat}{ty} {}({args})\n    {{", member.name);
                let _ = writeln!(self.out, "        {}\n    }}", send(self, call));
            }
        }
        self.out += "}\n\n";
    }

    fn event(&mut self, e: &Event) {
        let names: HashMap<_, _> = e.fields.iter().map(|f| (f.name.clone(), pascal(&f.name))).collect();
        self.docs("", &e.docs, &|n| names.get(n).cloned());
        let (name, cancel) = (&e.name, e.kind == "cancel");
        let base = if cancel { "CancellableEvent" } else { "Event" };
        let _ = writeln!(self.out, "public sealed partial class {name} : {base}, IEvent<{name}>\n{{");
        let changeable = changeable(&e.docs);
        for f in &e.fields {
            self.docs("    ", &f.docs, &|n| names.get(n).cloned());
            let property = pascal(&f.name);
            assert_ne!(&property, name, "a member cannot have the name of its class");
            let set = if changeable.contains(&f.name) { "set" } else { "internal init" };
            let initial = match self.initial(name, f) {
                Some(i) if matches!(f.ty, Ty::Text | Ty::List(_) | Ty::Bytes) || i == "null!" => format!(" = {i};"),
                _ => String::new(),
            };
            let _ = writeln!(self.out, "    public {} {property} {{ get; {set}; }}{initial}", self.ty(&f.ty));
        }
        let _ = writeln!(self.out, "    internal {name}() {{ }}");
        let _ = writeln!(self.out, "    static uint IEvent<{name}>.Number => 0x{:08x};", e.id);
        let _ = writeln!(self.out, "    static bool IEvent<{name}>.CanChange => {};", e.kind != "after");
        let _ = writeln!(self.out, "    static {name} IEvent<{name}>.Read(ref Reader r) => new()\n    {{");
        for f in &e.fields {
            let _ = writeln!(self.out, "        {} = {},", pascal(&f.name), self.read(&f.ty));
        }
        if cancel {
            self.out += "        Allowed = r.Bool(),\n";
        }
        self.out += "    };\n    internal override void Write(Writer w)\n    {\n";
        for f in &e.fields {
            let _ = writeln!(self.out, "        {}", self.write(&f.ty, &pascal(&f.name), 0));
        }
        if cancel {
            self.out += "        w.Bool(Allowed);\n";
        }
        self.out += "    }\n}\n\n";
    }
    fn take(&mut self) -> String {
        HEADER.to_string() + std::mem::take(&mut self.out).trim_end() + "\n"
    }
}

/// The fields the documentation says can be changed: `Change `role` and `reason`.`
fn changeable(docs: &[String]) -> Vec<String> {
    let text = docs.join(" ");
    let Some(start) = text.find("Change `") else { return Vec::new() };
    let sentence = &text[start..];
    let sentence = sentence.split(". ").next().unwrap_or(sentence);
    sentence.split('`').skip(1).step_by(2).map(Into::into).collect()
}

/// A method, or a property with what reads and sets it.
struct Member<'a> {
    name: String,
    property: bool,
    get: Option<&'a Call>,
    set: Option<&'a Call>,
}
fn members(group: &Group) -> Vec<Member<'_>> {
    let setter = |get: &Call| {
        let name = get.name.strip_prefix("is_").unwrap_or(&get.name);
        let special = SETTERS.iter().find(|s| s.0 == group.name && s.2 == get.name).map(|s| s.1);
        let fits = |c: &&Call| {
            c.change && c.args.len() == 1 && Some(&c.args[0].ty) == get.answer.as_ref()
                && (special == Some(&c.name) || c.name.strip_prefix("set_") == Some(name))
        };
        group.calls.iter().find(fits)
    };
    let is_property = |c: &Call| !c.change && c.args.is_empty();
    let used: Vec<&str> = group.calls.iter().filter(|c| is_property(c)).filter_map(setter).map(|c| c.name.as_str()).collect();
    let mut all = Vec::new();
    for call in group.calls.iter().filter(|c| !used.contains(&c.name.as_str())) {
        if is_property(call) {
            all.push(Member { name: pascal(&call.name), property: true, get: Some(call), set: setter(call) });
        } else {
            let plain = ["is_", "has_", "can_", "needs_"].iter().any(|p| call.name.starts_with(p));
            let verb = call.change || plain || ["knows", "raycast", "select"].contains(&call.name.as_str());
            let name = if verb { pascal(&call.name) } else { format!("Get{}", pascal(&call.name)) };
            all.push(Member { name, property: false, get: Some(call), set: None });
        }
    }
    all
}

/// The files under `sdk/csharp` with what is in them.
pub fn files() -> Vec<(&'static str, String)> {
    let model = Model::read();
    let mut paths = HashMap::new();
    for group in model.handles.iter().chain(&model.modules) {
        for m in members(group) {
            for call in [m.get, m.set].into_iter().flatten() {
                paths.insert(format!("{}::{}", group.name, call.name), format!("{}.{}", pascal(&group.name), m.name));
            }
        }
    }
    let defaults = model.enums.iter().filter(|e| e.default != 0 && !e.is_union());
    let defaults = defaults.map(|e| (e.name.clone(), e.variants[e.default].name.clone())).collect();
    let mut w = Writer { kinds: model.kinds(), defaults, paths, qualified: false, out: String::new() };

    w.out += "namespace RustSL;\n\n";
    for e in &model.enums {
        if e.is_union() { w.union(e) } else { w.enumeration(e) }
    }
    model.flags.iter().for_each(|f| w.flags(f));
    model.structs.iter().for_each(|s| w.structure(s));
    let types = w.take();

    w.out += "namespace RustSL;\n\n";
    model.handles.iter().for_each(|g| w.group(g, true));
    model.modules.iter().for_each(|g| w.group(g, false));
    let api = w.take();

    w.out += "namespace RustSL;\n\n";
    w.out += "/// <summary>Everything that happens in the game. Subscribe with <c>+=</c> in <c>OnEnable</c>.</summary>\n";
    w.out += "/// <remarks>Most things have two events. The one ending in <c>ing</c> comes before: <c>Cancel</c> keeps it from\n";
    w.out += "/// happening, and the properties that can be set change it. The other one comes after it really happened.</remarks>\n";
    w.out += "public static partial class Events\n{\n";
    for e in &model.events {
        let names: HashMap<_, _> = e.fields.iter().map(|f| (f.name.clone(), pascal(&f.name))).collect();
        w.docs("    ", &e.docs, &|n| names.get(n).cloned());
        let _ = writeln!(w.out, "    public static event Action<RustSL.{0}> {0} {{ add => On(value); remove => Off(value); }}", e.name);
    }
    w.out += "}\n\n";
    model.events.iter().for_each(|e| w.event(e));
    let events = w.take();

    vec![
        ("RustSL/Generated/Types.cs", types),
        ("RustSL/Generated/Api.cs", api),
        ("RustSL/Generated/Events.cs", events),
        ("Tests/Generated.cs", checks(&model, &mut w)),
    ]
}

/// Code that makes every call with given arguments, and reads and writes every event.
fn checks(model: &Model, w: &mut Writer) -> String {
    w.out += "using RustSL;\n\nstatic class Generated\n{\n";
    w.out += "    public static bool Event(uint id, ref Reader r, Writer w)\n    {\n        switch (id)\n        {\n";
    for e in &model.events {
        let _ = writeln!(w.out, "            case 0x{:08x}: Program.Copy<{}>(ref r, w); return true;", e.id, e.name);
    }
    w.out += "            default: return false;\n        }\n    }\n";
    w.out += "    public static bool Call(uint id, ref Reader r, Writer w)\n    {\n        switch (id)\n        {\n";
    for (group, handle) in model.handles.iter().map(|g| (g, true)).chain(model.modules.iter().map(|g| (g, false))) {
        let owner = pascal(&group.name);
        for m in members(group) {
            let this = if handle { "self".to_string() } else { owner.clone() };
            for (call, set) in [(m.get, false), (m.set, true)] {
                let Some(call) = call else { continue };
                let _ = write!(w.out, "            case 0x{:08x}:\n            {{\n                ", call.id);
                if handle {
                    let _ = write!(w.out, "var self = new {owner}(r.UInt()); ");
                }
                for (i, a) in call.args.iter().enumerate() {
                    let _ = write!(w.out, "var a{i} = {}; ", w.read(&a.ty));
                }
                let args = (0..call.args.len()).map(|i| format!("a{i}")).collect::<Vec<_>>().join(", ");
                let run = match (m.property, set) {
                    (true, true) => format!("{this}.{} = a0", m.name),
                    (true, false) => format!("{this}.{}", m.name),
                    _ => format!("{this}.{}({args})", m.name),
                };
                match &call.answer {
                    Some(ty) => {
                        let _ = writeln!(w.out, "var answer = {run}; {}", w.write(ty, "answer", 0));
                    }
                    None => {
                        let _ = writeln!(w.out, "{run};");
                    }
                }
                w.out += "                return true;\n            }\n";
            }
        }
    }
    w.out += "            default: return false;\n        }\n    }\n}\n";
    w.take()
}

/// Random events and calls as Rust writes them: `kind, id, length, bytes`, and for calls the
/// answer after that. The C# side has to come to the same bytes.
pub fn samples(per_kind: usize) -> Vec<u8> {
    use rand::{rngs::StdRng, Rng, SeedableRng};
    let mut rng = StdRng::seed_from_u64(1);
    // Mostly small numbers and letters, so that texts and lists come out right now and then.
    let mut random = |check: &dyn Fn(&[u8]) -> Option<Vec<u8>>| -> Vec<u8> {
        for _ in 0..1_000_000 {
            let data: Vec<u8> = (0..160)
                .map(|_| match rng.gen_range(0..10) {
                    0..=4 => rng.gen_range(0..3),
                    5..=6 => rng.gen_range(0..32),
                    7..=8 => rng.gen_range(97..123),
                    _ => rng.gen(),
                })
                .collect();
            if let Some(found) = check(&data) {
                return found;
            }
        }
        panic!("no luck with random bytes");
    };
    let mut out = Vec::new();
    let mut put = |kind: Option<u8>, id: u32, data: &[u8]| {
        if let Some(kind) = kind {
            out.push(kind);
            out.extend(id.to_le_bytes());
        }
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
    };
    for (index, (id, _)) in sl_plugin::events::EVENTS.iter().enumerate() {
        for _ in 0..per_kind {
            put(Some(0), *id, &random(&|d| sl_plugin::events::canonical_event(index, d)));
        }
    }
    for (id, _) in sl_plugin::api::calls() {
        for _ in 0..per_kind {
            put(Some(1), id, &random(&|d| sl_plugin::api::canonical(id, false, d)));
            put(None, 0, &random(&|d| sl_plugin::api::canonical(id, true, d)));
        }
    }
    out
}

#[test]
fn the_numbers_are_those_of_the_server() {
    let model = Model::read();
    let events: Vec<_> = model.events.iter().map(|e| (e.id, e.name.as_str())).collect();
    assert_eq!(events, sl_plugin::events::EVENTS);
    let groups = |list: &[Group], separator: &str| -> Vec<(u32, String)> {
        list.iter().flat_map(|g| g.calls.iter().map(move |c| (c.id, format!("{}{separator}{}", g.name, c.name)))).collect()
    };
    let mut calls = groups(&model.handles, ".");
    calls.extend(groups(&model.modules, "::"));
    let server: Vec<_> = sl_plugin::api::calls().map(|(id, name)| (id, name.to_string())).collect();
    assert_eq!(calls, server);
    for group in model.handles.iter().chain(&model.modules) {
        for call in &group.calls {
            assert_eq!(sl_plugin::api::is_change(call.id), Some(call.change), "{}", call.name);
        }
    }
}
#[test]
fn the_files_are_up_to_date() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sdk/csharp");
    for (path, text) in files() {
        let found = std::fs::read_to_string(root.join(path)).unwrap_or_default().replace("\r\n", "\n");
        assert!(found == text, "{path} is old: run `cargo run -p sl-csharp`");
    }
}
#[test]
fn names_and_changes() {
    assert_eq!([pascal("is_open"), pascal("CONTAINMENT_1"), pascal("SCP_079")], ["IsOpen", "Containment1", "Scp079"]);
    assert_eq!([camel("clear_previous"), camel("lock")], ["clearPrevious", "@lock"]);
    let docs = |t: &str| vec![t.to_string()];
    assert_eq!(changeable(&docs("Change `role` and `flags`. Not `old`.")), ["role", "flags"]);
    assert_eq!(changeable(&docs("Change `damage.amount`.")), ["damage.amount"]);
    assert!(changeable(&docs("The `player` is gone.")).is_empty());
}
#[test]
fn the_sdk_has_the_version_of_the_server() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let version = env!("CARGO_PKG_VERSION");
    for (path, text) in [
        ("sdk/csharp/Sdk/RustSL.Plugin.csproj", format!("<Version>{version}</Version>")),
        ("sdk/csharp/Sdk/README.md", format!("RustSL.Plugin/{version}")),
        ("sdk/csharp/Example/Example.csproj", format!("RustSL.Plugin/{version}")),
        ("sdk/csharp/Template/MyPlugin.csproj", format!("RustSL.Plugin/{version}")),
        ("docs/PLUGINS-CSHARP.md", format!("RustSL.Plugin/{version}")),
        ("assets/badges/release.svg", format!("release: v{version}")),
    ] {
        assert!(std::fs::read_to_string(root.join(path)).unwrap().contains(&text), "{path} has another version");
    }
}
