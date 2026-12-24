using System.Text.Json.Serialization;

namespace Segno.WinUI.Services;

/// <summary>How the small files are read and written, made by the compiler: .NET's reflection for it takes
/// time at every start.</summary>
[JsonSerializable(typeof(Dictionary<string, string>))]
[JsonSerializable(typeof(SignedIn))]
[JsonSerializable(typeof(WindowPlacement.Stored))]
internal sealed partial class StoredJson : JsonSerializerContext;
