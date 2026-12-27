// Finds what compiles but cannot work in a plugin: there is one thread and no sockets.
using System.Collections.Immutable;
using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Diagnostics;
using Microsoft.CodeAnalysis.Operations;

namespace Patina.Generator;

[DiagnosticAnalyzer(LanguageNames.CSharp)]
public sealed class ThreadAnalyzer : DiagnosticAnalyzer
{
    private static readonly DiagnosticDescriptor rule = new("PAT006", "Does not work in plugins",
        "{0} does not work in a plugin: use {1}", "Patina", DiagnosticSeverity.Error, true);
    private const string Later = "Timers", Web = "Http";
    /// <summary>Types, or methods of types.</summary>
    private static readonly (string Type, string? Method, string Instead)[] broken =
    [
        ("System.Net.Http.HttpClient", null, Web),
        ("System.Net.WebClient", null, Web),
        ("System.Net.WebRequest", null, Web),
        ("System.Net.Sockets.Socket", null, Web),
        ("System.Net.Sockets.TcpClient", null, Web),
        ("System.Net.Sockets.UdpClient", null, Web),
        ("System.Threading.Thread", null, Later),
        ("System.Threading.Timer", null, Later),
        ("System.Threading.PeriodicTimer", null, Later),
        ("System.Timers.Timer", null, Later),
        ("System.Threading.ThreadPool", null, Later),
        ("System.Threading.Tasks.Parallel", null, "a loop"),
        ("System.Threading.Tasks.Task", "Run", Later),
        ("System.Threading.Tasks.Task", "Delay", Later + ".Delay"),
        ("System.Threading.Tasks.Task", "Wait", "await"),
        ("System.Threading.Tasks.Task", "WaitAll", "await"),
        ("System.Threading.Tasks.TaskFactory", "StartNew", Later),
    ];

    public override ImmutableArray<DiagnosticDescriptor> SupportedDiagnostics => [rule];
    public override void Initialize(AnalysisContext context)
    {
        context.ConfigureGeneratedCodeAnalysis(GeneratedCodeAnalysisFlags.None);
        context.EnableConcurrentExecution();
        context.RegisterOperationAction(static c => Check(c, ((IObjectCreationOperation)c.Operation).Type, null), OperationKind.ObjectCreation);
        context.RegisterOperationAction(static c =>
        {
            var method = ((IInvocationOperation)c.Operation).TargetMethod;
            if (method.IsStatic || method.Name is "Wait") Check(c, method.ContainingType, method.Name);
            else if (method.Name == "StartNew") Check(c, method.ContainingType, method.Name);
        }, OperationKind.Invocation);
    }
    private static void Check(OperationAnalysisContext context, ITypeSymbol? type, string? method)
    {
        if (type is null) return;
        var name = type.OriginalDefinition.ToDisplayString(new SymbolDisplayFormat(typeQualificationStyle: SymbolDisplayTypeQualificationStyle.NameAndContainingTypesAndNamespaces));
        var found = broken.FirstOrDefault(b => b.Type == name && (b.Method is null || b.Method == method));
        if (found.Type is null) return;
        var text = type.Name + (method is null ? "" : "." + method);
        context.ReportDiagnostic(Diagnostic.Create(rule, context.Operation.Syntax.GetLocation(), text, found.Instead));
    }
}
