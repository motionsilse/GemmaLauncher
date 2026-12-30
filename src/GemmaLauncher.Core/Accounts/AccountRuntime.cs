using System.Security.Cryptography;
namespace GemmaLauncher.Core.Accounts;

public sealed class AccountRuntime(AccountStateStore store, IInstallationService installer)
{
    public const string Version = "8.1.41";
    public const string ExecutableSha256 = "8E54DDE2292AAC6AB70B31DD664B04F5E22932A87A5ECE1A862C471030CB5073";
    public static RuntimePackage Package => new()
    {
        Version = Version,
        Url = $"https://github.com/router-for-me/CLIProxyAPI/releases/download/v{Version}/CLIProxyAPI_{Version}_windows_amd64.zip",
        Bytes = 31017354,
        Sha256 = "d343e7db6ad692ca459605f6c85c46688a322904bae05bc75089ac0815915798",
        ExecutableRelativePath = "cli-proxy-api.exe"
    };
    public async Task<string> EnsureAsync(IProgress<ConnectionProgress>? progress, CancellationToken ct)
    {
        store.RequireOwnership();
        var legacy = Path.Combine(store.DirectoryPath, "runtime", Version, "cli-proxy-api.exe");
        store.CheckPath(legacy);
        progress?.Report(new(AccountPreparationStage.CheckingRuntime));
        if (File.Exists(legacy) && await MatchesAsync(legacy, ct)) return legacy;
        var path = await installer.EnsureRuntimeAsync(Package, new RuntimeProgress(progress), ct);
        store.CheckPath(path);
        if (!await MatchesAsync(path, ct)) throw new ConnectionFailure("runtime_checksum_mismatch");
        return path;
    }
    private sealed class RuntimeProgress(IProgress<ConnectionProgress>? progress) : IProgress<InstallationProgress>
    {
        // Forward in order; the UI owns dispatching. Verification/ready must not
        // look like the runtime has started downloading again after extraction.
        public void Report(InstallationProgress value) => progress?.Report(new(value.Stage switch
        {
            "extracting" => AccountPreparationStage.ExtractingRuntime,
            "verifying" or "ready" => AccountPreparationStage.CheckingRuntime,
            _ => AccountPreparationStage.DownloadingRuntime
        }, value.CompletedBytes, value.TotalBytes));
    }
    internal static async Task<bool> MatchesAsync(string path, CancellationToken ct)
    {
        await using var input = File.OpenRead(path);
        return input.Length == 92990464 && Convert.ToHexString(await SHA256.HashDataAsync(input, ct)) == ExecutableSha256;
    }
}
