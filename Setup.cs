using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;

class Setup {
    static bool Portuguese;

    static string Text(string en, string pt) {
        return Portuguese ? pt : en;
    }

    static bool Ask(string question) {
        Console.Write(question + Text(" [y/N] ", " [s/N] "));
        var answer = (Console.ReadLine() ?? "").Trim().ToLowerInvariant();
        return answer == Text("y", "s") || answer == Text("yes", "sim");
    }

    static string ChooseAction() {
        var npm = Path.Combine(Environment.GetEnvironmentVariable("APPDATA"), "npm");
        if (File.Exists(Path.Combine(npm, "nitrosense-cli.install.json")) &&
            File.Exists(Path.Combine(npm, "nitrosense.exe"))) {
            Console.WriteLine(Text("NitroSense CLI is already installed for this user.",
                "O NitroSense CLI já está instalado para este usuário."));
            Console.WriteLine("  1  " + Text("Update or reinstall", "Atualizar ou reinstalar"));
            Console.WriteLine("  2  " + Text("Uninstall", "Desinstalar"));
            Console.WriteLine("  0  " + Text("Cancel", "Cancelar"));
            Console.Write(Text("Choose an option: ", "Escolha uma opção: "));
            switch ((Console.ReadLine() ?? "").Trim()) {
                case "1": return " -KeepStartup";
                case "2":
                    Console.WriteLine(Text("Setup will remove the CLI shortcuts and restore any Acer tasks the CLI disabled.",
                        "O instalador vai remover os atalhos do CLI e restaurar as tarefas da Acer que o CLI desativou."));
                    Console.WriteLine(Text("Your saved preferences will be kept.", "Suas preferências salvas serão mantidas."));
                    return Ask(Text("Uninstall NitroSense CLI?", "Desinstalar o NitroSense CLI?")) ? " -Remove" : null;
                default: return null;
            }
        }
        if (!Ask(Text("Install NitroSense CLI for this user?", "Instalar o NitroSense CLI para este usuário?"))) return null;
        var options = Ask(Text("Create a desktop shortcut?", "Criar um atalho na área de trabalho?")) ? " -DesktopShortcut" : "";
        if (!Ask(Text("Restore CLI preferences at sign-in (Windows may request administrator approval)?",
            "Restaurar as preferências do CLI ao entrar no Windows (pode solicitar permissão de administrador)?")))
            options += " -KeepStartup";
        return options;
    }

    static int Run(string dir, string options, bool verify) {
        var ps = Path.Combine(Environment.SystemDirectory, @"WindowsPowerShell\v1.0\powershell.exe");
        var script = Path.Combine(dir, "install.ps1");
        var info = new ProcessStartInfo(ps, "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"" +
            script + "\" -Packaged" + Text("", " -Portuguese") + options);
        info.UseShellExecute = false;
        if (verify) {
            info.Arguments += " -DesktopDirectory \"" + dir + "\"";
            info.EnvironmentVariables["APPDATA"] = dir;
            info.EnvironmentVariables["LOCALAPPDATA"] = dir;
            info.EnvironmentVariables["PATH"] = Path.Combine(dir, "npm") + ";" + Environment.GetEnvironmentVariable("PATH");
        }
        using (var process = Process.Start(info)) {
            process.WaitForExit();
            return process.ExitCode;
        }
    }

    static int Main(string[] args) {
        bool verify = args.Length == 1 && args[0] == "--verify";
        var dir = Path.Combine(Path.GetTempPath(), Guid.NewGuid().ToString());
        try {
            Console.WriteLine("NitroSense CLI | Windows x64");
            if (!verify) {
                Console.WriteLine("  1  English (default)");
                Console.WriteLine("  2  Português (Brasil)");
                Console.Write("Language / Idioma [1/2]: ");
                var choice = Console.ReadLine();
                if (choice == null) return 0;
                choice = choice.Trim();
                if (choice != "" && choice != "1" && choice != "2") return 0;
                Portuguese = choice == "2";
            }
            var options = verify ? " -KeepStartup -DesktopShortcut" : ChooseAction();
            if (options == null) return 0;
            Directory.CreateDirectory(dir);
            foreach (var name in new[] { "nitrosense.exe", "install.ps1" }) {
                using (var input = Assembly.GetExecutingAssembly().GetManifestResourceStream(name))
                using (var output = File.Open(Path.Combine(dir, name), FileMode.CreateNew))
                    input.CopyTo(output);
            }
            int result = Run(dir, options, verify);
            if (!verify || result != 0) return result;

            // Exercise upgrade and removal inside the same temporary profile.
            var exe = Path.Combine(dir, "npm", "nitrosense.exe");
            var marker = Path.Combine(dir, "npm", "nitrosense-cli.install.json");
            var link = Path.Combine(dir, "NitroSense CLI.lnk");
            Portuguese = true;
            if (Run(dir, " -KeepStartup", true) != 0 ||
                File.ReadAllText(Path.Combine(dir, "NitroSense-CLI", "preferences", "language.txt")).Trim() != "pt-BR" ||
                !File.Exists(exe) || !File.Exists(marker) || !File.Exists(link)) return 1;
            if (Run(dir, " -Remove", true) != 0 ||
                File.Exists(exe) || File.Exists(marker) || File.Exists(link)) return 1;
            Console.WriteLine(Text("Verification complete.", "Verificação concluída."));
            return 0;
        } catch (Exception e) {
            Console.Error.WriteLine(e.Message);
            return 1;
        } finally {
            if (Directory.Exists(dir)) Directory.Delete(dir, true);
            if (!verify && !Console.IsInputRedirected) {
                Console.WriteLine(Text("Press Enter to close.", "Pressione Enter para fechar."));
                Console.ReadLine();
            }
        }
    }
}
