using System.Text;

namespace Patina;

/// <summary>Web requests, like to a Discord webhook. The game goes on while one waits for its answer.</summary>
/// <remarks><c>HttpClient</c> does not work in plugins. Write JSON with <c>System.Text.Json.Nodes.JsonObject</c>.</remarks>
public static class Http
{
    // Answered by crates/sl-plugins/src/http.rs.
    private const uint SendCall = 0xa753563f, DoneCall = 0x6b0da02a;
    private static readonly Dictionary<uint, TaskCompletionSource<HttpResponse>> waiting = [];

    public static Task<HttpResponse> Get(string url) => Send(new("GET", url));
    public static Task<HttpResponse> Post(string url, string text, string type = "application/json") =>
        Send(new("POST", url) { Text = text, Headers = { ["Content-Type"] = type } });
    /// <summary>Sends a request. Awaiting it throws an <see cref="HttpRequestException"/> if there is no answer.</summary>
    public static Task<HttpResponse> Send(HttpRequest request)
    {
        var w = Wire.Args();
        w.Text(request.Method);
        w.Text(request.Url);
        w.UInt((uint)request.Headers.Count);
        foreach (var (name, value) in request.Headers)
        {
            w.Text(name);
            w.Text(value);
        }
        w.Bytes(request.Body);
        w.Float(request.Timeout);
        var number = Wire.Ask(SendCall, w).UInt();
        return (waiting[number] = new()).Task;
    }

    /// <summary>Looks for answers.</summary>
    internal static void Tick()
    {
        if (waiting.Count == 0) return;
        var done = Wire.Ask(DoneCall, Wire.Args()).List(static (ref Reader r) =>
        {
            var number = r.UInt();
            if (r.UInt() != 0) return (number, null, r.Text());
            var status = (int)r.UInt();
            var headers = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
            foreach (var (name, value) in r.List(static (ref Reader r) => (r.Text(), r.Text())))
                headers[name] = headers.TryGetValue(name, out var before) ? $"{before}, {value}" : value;
            return (number, (HttpResponse?)new HttpResponse(status, headers, r.Bytes()), "");
        });
        foreach (var (number, response, problem) in done)
        {
            if (!waiting.Remove(number, out var task)) continue;
            if (response is not null) task.SetResult(response);
            else task.SetException(new HttpRequestException(problem));
        }
    }
}

public sealed class HttpRequest(string method, string url)
{
    public string Method { get; } = method;
    public string Url { get; } = url;
    public Dictionary<string, string> Headers { get; } = [];
    public byte[] Body { get; set; } = [];
    /// <summary>The <see cref="Body"/> as text.</summary>
    public string Text { get => Encoding.UTF8.GetString(Body); set => Body = Encoding.UTF8.GetBytes(value); }
    /// <summary>The seconds to wait for all of the answer.</summary>
    public float Timeout { get; set; } = 30;
}

public sealed class HttpResponse
{
    internal HttpResponse(int status, Dictionary<string, string> headers, byte[] body) => (Status, Headers, Body) = (status, headers, body);
    /// <summary>The number of the answer, like 200 or 404.</summary>
    public int Status { get; }
    public bool IsSuccess => Status is >= 200 and < 300;
    public IReadOnlyDictionary<string, string> Headers { get; }
    public byte[] Body { get; }
    /// <summary>The <see cref="Body"/> as text.</summary>
    public string Text => Encoding.UTF8.GetString(Body);
}
