using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Net;
using System.Security.Cryptography;
using System.Text.RegularExpressions;

namespace L4D2R.Launcher
{
    /// Brings the source folder up to GitHub main before a build. The record of
    /// the last update (path and hash of every file) tells local edits from old
    /// files: edits are kept, and a file edited on both sides stops the update
    /// before anything is written.
    internal sealed class SourceUpdater
    {
        private const string Repository = "NoConfigs/L4D2R";
        private readonly string root;
        private readonly Action<string> log;
        private readonly Func<bool> cancelled;
        // Replaced by the self-tests, which never use the network.
        internal Func<string> Latest = DownloadLatest;
        internal Func<string, byte[]> Archive;
        internal string RecordPath { get { return Path.Combine(root, "runtime/source-sync.txt"); } }
        internal SourceUpdater(string root, Action<string> log, Func<bool> cancelled)
        {
            this.root = Path.GetFullPath(root); this.log = log; this.cancelled = cancelled; Archive = DownloadArchive;
        }
        private static HttpWebRequest Request(string url)
        {
            ServicePointManager.SecurityProtocol |= (SecurityProtocolType)3072; // TLS 1.2
            var request = (HttpWebRequest)WebRequest.Create(url);
            request.UserAgent = "L4D2R-Launcher"; request.Timeout = request.ReadWriteTimeout = 30000;
            return request;
        }
        private static string DownloadLatest()
        {
            var request = Request("https://api.github.com/repos/" + Repository + "/commits/main");
            request.Accept = "application/vnd.github.sha";
            using (var response = request.GetResponse())
            using (var reader = new StreamReader(response.GetResponseStream())) return reader.ReadToEnd().Trim();
        }
        private byte[] DownloadArchive(string commit)
        {
            using (var response = Request("https://codeload.github.com/" + Repository + "/zip/" + commit).GetResponse())
            using (var stream = response.GetResponseStream())
            using (var memory = new MemoryStream())
            {
                var buffer = new byte[81920]; int read;
                while ((read = stream.Read(buffer, 0, buffer.Length)) > 0) { Check(); memory.Write(buffer, 0, read); }
                return memory.ToArray();
            }
        }
        private void Check() { if (cancelled()) throw new OperationCanceledException("Update cancelled. Your source was not changed."); }
        /// The public README and docs differ from the working folder's on purpose.
        internal static bool Managed(string path)
        {
            return path != "README.md" && path != "ios/README.md" && !path.StartsWith("docs/", StringComparison.Ordinal);
        }
        /// Line endings do not count as an edit.
        internal static string Hash(byte[] bytes)
        {
            var text = new byte[bytes.Length]; int n = 0;
            for (int i = 0; i < bytes.Length; i++)
                if (bytes[i] != 13 || i + 1 >= bytes.Length || bytes[i + 1] != 10) text[n++] = bytes[i];
            using (var sha = SHA256.Create()) return BitConverter.ToString(sha.ComputeHash(text, 0, n)).Replace("-", "");
        }
        private string Local(string path)
        {
            string full = Path.GetFullPath(Path.Combine(root, path));
            if (!full.StartsWith(root.TrimEnd('\\') + "\\", StringComparison.OrdinalIgnoreCase)) throw new InvalidOperationException("Unsafe path in the update: " + path);
            return full;
        }
        private string LocalHash(string path)
        {
            string full = Local(path);
            return File.Exists(full) ? Hash(File.ReadAllBytes(full)) : null;
        }
        internal static Dictionary<string, byte[]> Unpack(byte[] archive)
        {
            var files = new Dictionary<string, byte[]>(StringComparer.Ordinal);
            using (var zip = new ZipArchive(new MemoryStream(archive), ZipArchiveMode.Read))
                foreach (var entry in zip.Entries)
                {
                    // GitHub puts everything under one "<repo>-<commit>/" folder.
                    string path = entry.FullName.Substring(entry.FullName.IndexOf('/') + 1);
                    if (path.Length == 0 || path.EndsWith("/") || !Managed(path)) continue;
                    using (var stream = entry.Open())
                    using (var memory = new MemoryStream()) { stream.CopyTo(memory); files[path] = memory.ToArray(); }
                }
            if (!files.ContainsKey("Cargo.toml") || !files.ContainsKey("src/main.rs")) throw new IOException("The downloaded source is incomplete.");
            return files;
        }
        internal static string Record(string commit, Dictionary<string, byte[]> files)
        {
            return commit + "\n" + String.Join("\n", files.OrderBy(f => f.Key, StringComparer.Ordinal).Select(f => Hash(f.Value) + " " + f.Key)) + "\n";
        }
        internal void Run()
        {
            if (Directory.Exists(Path.Combine(root, ".git")) || File.Exists(Path.Combine(root, ".git")))
            {
                log("This is a Git checkout, so the launcher leaves its source alone. Run \"git pull\" to update it.");
                return;
            }
            log("Checking GitHub for newer source…");
            string commit; Dictionary<string, byte[]> remote;
            string[] record = Files.Read(RecordPath).Split(new[] { '\n' }, StringSplitOptions.RemoveEmptyEntries).Select(l => l.Trim()).ToArray();
            try
            {
                commit = Latest();
                if (!Regex.IsMatch(commit, "^[0-9a-f]{40}$")) throw new IOException("GitHub returned an unexpected reply.");
                Check();
                if (record.Length > 0 && record[0] == commit) { log("Source is up to date (" + commit.Substring(0, 7) + ")."); return; }
                log("Downloading source " + commit.Substring(0, 7) + "…");
                remote = Unpack(Archive(commit));
            }
            catch (WebException e) { throw Failed(e); }
            catch (IOException e) { throw Failed(e); }
            catch (InvalidDataException e) { throw Failed(e); }
            Check();
            var known = new Dictionary<string, string>(StringComparer.Ordinal);
            foreach (string line in record.Skip(1)) { int at = line.IndexOf(' '); if (at > 0) known[line.Substring(at + 1)] = line.Substring(0, at); }

            var write = new List<string>(); var delete = new List<string>(); var kept = new List<string>(); var conflicts = new List<string>();
            foreach (var file in remote)
            {
                string mine = LocalHash(file.Key), theirs = Hash(file.Value), old;
                bool seen = known.TryGetValue(file.Key, out old);
                if (mine == theirs) continue;
                if (seen && old == theirs) { kept.Add(file.Key); continue; } // only edited here
                // Without any record, nothing tells an edit from an old file: it is replaced, with a backup.
                if (mine == null ? !seen : seen ? mine == old : record.Length == 0) write.Add(file.Key);
                else conflicts.Add(file.Key);
            }
            foreach (var file in known.Where(f => Managed(f.Key) && !remote.ContainsKey(f.Key)))
            {
                string mine = LocalHash(file.Key);
                if (mine == file.Value) delete.Add(file.Key);
                else if (mine != null) conflicts.Add(file.Key);
            }
            if (conflicts.Count > 0)
            {
                foreach (string path in conflicts) log("Changed both here and on GitHub: " + path);
                throw new InvalidOperationException("Update stopped: " + conflicts.Count + " file(s) changed both here and on GitHub (see the Build log). Nothing was changed. Merge them, or turn off Update from GitHub to build this folder as it is.");
            }
            Check();
            Apply(commit, remote, write, delete);
            foreach (string path in kept) log("Kept your local version: " + path);
            log("Source updated to " + commit.Substring(0, 7) + ": " + write.Count + " file(s) written, " + delete.Count + " removed, " + kept.Count + " local edit(s) kept.");
            if (write.Any(p => p.StartsWith("launcher/", StringComparison.Ordinal))) log("The launcher itself changed too. Close it and run tools/build-launcher.ps1 to rebuild it.");
        }
        private static Exception Failed(Exception e)
        {
            return new InvalidOperationException("Could not get updates from GitHub: " + e.Message + " Nothing was changed. Try again, or turn off Update from GitHub to build this folder as it is.", e);
        }
        private void Apply(string commit, Dictionary<string, byte[]> remote, List<string> write, List<string> delete)
        {
            string backup = Path.Combine(root, "local-research/source-backups/" + DateTime.Now.ToString("yyyyMMdd-HHmmss-fff"));
            var replaced = write.Concat(delete).Where(p => File.Exists(Local(p))).ToList();
            foreach (string path in replaced)
            {
                string copy = Path.Combine(backup, path);
                Directory.CreateDirectory(Path.GetDirectoryName(copy)); File.Copy(Local(path), copy);
            }
            if (replaced.Count > 0) log("Previous files saved in " + backup);
            var touched = new List<string>();
            try
            {
                foreach (string path in write)
                {
                    string full = Local(path);
                    Directory.CreateDirectory(Path.GetDirectoryName(full));
                    touched.Add(path); File.WriteAllBytes(full, remote[path]);
                }
                foreach (string path in delete) { touched.Add(path); File.Delete(Local(path)); }
                Files.Write(RecordPath, Record(commit, remote));
            }
            catch
            {
                // Never leave a half-updated source tree.
                foreach (string path in touched)
                {
                    string copy = Path.Combine(backup, path);
                    try { if (File.Exists(copy)) File.Copy(copy, Local(path), true); else File.Delete(Local(path)); }
                    catch (IOException) { log("Could not restore " + path + "; its copy is in " + backup); }
                    catch (UnauthorizedAccessException) { log("Could not restore " + path + "; its copy is in " + backup); }
                }
                throw;
            }
        }
    }
}
