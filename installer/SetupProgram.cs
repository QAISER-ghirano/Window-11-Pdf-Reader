using System;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.IO;
using System.IO.Compression;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;
using Microsoft.Win32;

[assembly: AssemblyTitle("Rust Pdf Setup")]
[assembly: AssemblyDescription("Installer for Rust Pdf for Windows 11")]
[assembly: AssemblyCompany("Rust Pdf Contributors")]
[assembly: AssemblyProduct("Rust Pdf")]
[assembly: AssemblyCopyright("Copyright (c) 2026 Rust Pdf Contributors")]
[assembly: AssemblyVersion("3.0.0.0")]
[assembly: AssemblyFileVersion("3.0.0.0")]

namespace PdfReaderSetup
{
    [StructLayout(LayoutKind.Sequential, Pack = 4)]
    internal struct PropertyKey
    {
        public Guid fmtid;
        public uint pid;
    }

    [StructLayout(LayoutKind.Explicit)]
    internal struct PropVariant : IDisposable
    {
        [FieldOffset(0)] public ushort vt;
        [FieldOffset(8)] public IntPtr pointerValue;

        public static PropVariant FromString(string value)
        {
            PropVariant pv = new PropVariant();
            pv.vt = 31; // VT_LPWSTR
            pv.pointerValue = Marshal.StringToCoTaskMemUni(value);
            return pv;
        }

        public void Dispose()
        {
            if (vt == 31 && pointerValue != IntPtr.Zero)
            {
                Marshal.FreeCoTaskMem(pointerValue);
                pointerValue = IntPtr.Zero;
                vt = 0;
            }
        }
    }

    [ComImport]
    [Guid("00021401-0000-0000-C000-000000000046")]
    internal class ShellLinkCoClass { }

    [ComImport]
    [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    [Guid("000214F9-0000-0000-C000-000000000046")]
    internal interface IShellLinkW
    {
        void GetPath([Out, MarshalAs(UnmanagedType.LPWStr)] System.Text.StringBuilder pszFile, int cchMaxPath, IntPtr pfd, uint fFlags);
        void GetIDList(out IntPtr ppidl);
        void SetIDList(IntPtr pidl);
        void GetDescription([Out, MarshalAs(UnmanagedType.LPWStr)] System.Text.StringBuilder pszName, int cchMaxName);
        void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string pszName);
        void GetWorkingDirectory([Out, MarshalAs(UnmanagedType.LPWStr)] System.Text.StringBuilder pszDir, int cchMaxPath);
        void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string pszDir);
        void GetArguments([Out, MarshalAs(UnmanagedType.LPWStr)] System.Text.StringBuilder pszArgs, int cchMaxPath);
        void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string pszArgs);
        void GetHotkey(out short pwHotkey);
        void SetHotkey(short wHotkey);
        void GetShowCmd(out int piShowCmd);
        void SetShowCmd(int iShowCmd);
        void GetIconLocation([Out, MarshalAs(UnmanagedType.LPWStr)] System.Text.StringBuilder pszIconPath, int cchIconPath, out int piIcon);
        void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string pszIconPath, int iIcon);
        void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string pszPathRel, uint dwReserved);
        void Resolve(IntPtr hwnd, uint fFlags);
        void SetPath([MarshalAs(UnmanagedType.LPWStr)] string pszFile);
    }

    [ComImport]
    [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    [Guid("0000010b-0000-0000-C000-000000000046")]
    internal interface IPersistFile
    {
        void GetClassID(out Guid pClassID);
        [PreserveSig] int IsDirty();
        void Load([MarshalAs(UnmanagedType.LPWStr)] string pszFileName, uint dwMode);
        void Save([MarshalAs(UnmanagedType.LPWStr)] string pszFileName, [MarshalAs(UnmanagedType.Bool)] bool fRemember);
        void SaveCompleted([MarshalAs(UnmanagedType.LPWStr)] string pszFileName);
        void GetCurFile([MarshalAs(UnmanagedType.LPWStr)] out string ppszFileName);
    }

    [ComImport]
    [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    [Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99")]
    internal interface IPropertyStore
    {
        void GetCount(out uint cProps);
        void GetAt(uint iProp, out PropertyKey pkey);
        void GetValue(ref PropertyKey key, out PropVariant pv);
        void SetValue(ref PropertyKey key, ref PropVariant pv);
        void Commit();
    }

    internal static class NativeMethods
    {
        [DllImport("shell32.dll")]
        public static extern void SHChangeNotify(int wEventId, int uFlags, IntPtr dwItem1, IntPtr dwItem2);
    }

    internal static class InstallerEngine
    {
        public const string AppName = "Rust Pdf";
        public const string AppVersion = "3.0.0";
        public const string AppUserModelId = "RustPdfReader.Windows11";
        public const string Publisher = "Rust Pdf Contributors";
        public const string ExeName = "Rust Pdf.exe";
        public const string UninstallerExeName = "Uninstall Rust Pdf.exe";
        public const string ProgId = "RustPdfReader.Document.1";
        public const string UninstallRegSubKey = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\RustPdfReader";

        public static string GetDefaultInstallDir()
        {
            string localAppData = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            return Path.Combine(localAppData, @"Programs\Rust Pdf");
        }

        public static void StopRunningAppInstances()
        {
            string[] names = new string[] { "Rust Pdf", "Rust PDF Reader", "PDF Reader", "PdfReader" };
            int myPid = Process.GetCurrentProcess().Id;
            for (int n = 0; n < names.Length; n++)
            {
                try
                {
                    Process[] procs = Process.GetProcessesByName(names[n]);
                    for (int i = 0; i < procs.Length; i++)
                    {
                        try
                        {
                            if (procs[i].Id != myPid)
                            {
                                procs[i].Kill();
                                procs[i].WaitForExit(4000);
                            }
                        }
                        catch { }
                    }
                }
                catch { }
            }
        }

        public static long ExtractPayload(string targetDir, Action<int, string> onProgress)
        {
            Assembly asm = Assembly.GetExecutingAssembly();
            Stream resStream = asm.GetManifestResourceStream("PdfReader.Payload.zip");
            if (resStream == null)
            {
                throw new InvalidOperationException("Installer payload resource was not found inside Setup executable.");
            }

            long totalBytesExtracted = 0;
            Directory.CreateDirectory(targetDir);

            using (resStream)
            using (ZipArchive archive = new ZipArchive(resStream, ZipArchiveMode.Read))
            {
                int total = Math.Max(1, archive.Entries.Count);
                for (int i = 0; i < archive.Entries.Count; i++)
                {
                    ZipArchiveEntry entry = archive.Entries[i];
                    string relativePath = entry.FullName.Replace('/', Path.DirectorySeparatorChar);
                    string fullDest = Path.GetFullPath(Path.Combine(targetDir, relativePath));

                    // Zip-slip guard
                    string normalizedRoot = Path.GetFullPath(targetDir).TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar;
                    if (!fullDest.StartsWith(normalizedRoot, StringComparison.OrdinalIgnoreCase))
                    {
                        continue;
                    }

                    if (string.IsNullOrEmpty(entry.Name))
                    {
                        Directory.CreateDirectory(fullDest);
                        continue;
                    }

                    string parentDir = Path.GetDirectoryName(fullDest);
                    if (!string.IsNullOrEmpty(parentDir))
                    {
                        Directory.CreateDirectory(parentDir);
                    }

                    using (Stream entryStream = entry.Open())
                    using (FileStream outStream = new FileStream(fullDest, FileMode.Create, FileAccess.Write, FileShare.None))
                    {
                        entryStream.CopyTo(outStream);
                        totalBytesExtracted += outStream.Length;
                    }

                    int pct = 5 + (int)Math.Round(((i + 1) * 85.0) / total);
                    if (onProgress != null && (i % 8 == 0 || i == total - 1))
                    {
                        onProgress(pct, "Extracting " + entry.Name + "...");
                    }
                }
            }

            return totalBytesExtracted;
        }

        public static void CreateShortcut(string shortcutPath, string targetExe, string workingDir, string iconPath, string description)
        {
            string parent = Path.GetDirectoryName(shortcutPath);
            if (!string.IsNullOrEmpty(parent))
            {
                Directory.CreateDirectory(parent);
            }

            try
            {
                IShellLinkW link = (IShellLinkW)new ShellLinkCoClass();
                link.SetPath(targetExe);
                link.SetWorkingDirectory(workingDir);
                link.SetIconLocation(iconPath, 0);
                link.SetDescription(description);

                // Stamp System.AppUserModel.ID so Windows 11 pins PDF Reader cleanly to Start & Taskbar!
                IPropertyStore propStore = (IPropertyStore)link;
                PropertyKey appIdKey = new PropertyKey
                {
                    fmtid = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"),
                    pid = 5
                };
                using (PropVariant pv = PropVariant.FromString(AppUserModelId))
                {
                    PropVariant pvCopy = pv;
                    propStore.SetValue(ref appIdKey, ref pvCopy);
                    propStore.Commit();
                }

                IPersistFile persistFile = (IPersistFile)link;
                persistFile.Save(shortcutPath, true);
                Marshal.ReleaseComObject(link);
                return;
            }
            catch
            {
                // Fallback to WScript.Shell if COM IShellLinkW fails
            }

            Type shellType = Type.GetTypeFromProgID("WScript.Shell");
            if (shellType == null)
            {
                return;
            }

            object shell = Activator.CreateInstance(shellType);
            object shortcut = shellType.InvokeMember("CreateShortcut", BindingFlags.InvokeMethod, null, shell, new object[] { shortcutPath });
            Type scType = shortcut.GetType();
            scType.InvokeMember("TargetPath", BindingFlags.SetProperty, null, shortcut, new object[] { targetExe });
            scType.InvokeMember("WorkingDirectory", BindingFlags.SetProperty, null, shortcut, new object[] { workingDir });
            scType.InvokeMember("IconLocation", BindingFlags.SetProperty, null, shortcut, new object[] { iconPath + ",0" });
            scType.InvokeMember("Description", BindingFlags.SetProperty, null, shortcut, new object[] { description });
            scType.InvokeMember("Save", BindingFlags.InvokeMethod, null, shortcut, null);
        }

        public static void RegisterWindowsIntegration(
            string installDir,
            long installedBytes,
            bool createDesktopShortcut,
            bool createStartMenuShortcut,
            bool registerPdfAssociation)
        {
            string exePath = Path.Combine(installDir, ExeName);
            string uninstallerPath = Path.Combine(installDir, UninstallerExeName);
            string icoPath = Path.Combine(installDir, @"Assets\AppIcon.ico");
            if (!File.Exists(icoPath))
            {
                icoPath = exePath;
            }

            // Clean up legacy "PDF Reader" shortcuts from earlier installs so there are no duplicates
            TryDeleteFile(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), "PDF Reader.lnk"));
            TryDeleteFile(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), "PDF Reader.lnk"));

            if (createStartMenuShortcut)
            {
                string startMenuLnk = Path.Combine(
                    Environment.GetFolderPath(Environment.SpecialFolder.Programs),
                    "Rust Pdf.lnk");
                CreateShortcut(startMenuLnk, exePath, installDir, icoPath, AppName);
            }

            if (createDesktopShortcut)
            {
                string desktopLnk = Path.Combine(
                    Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),
                    "Rust Pdf.lnk");
                CreateShortcut(desktopLnk, exePath, installDir, icoPath, AppName);
            }

            if (registerPdfAssociation)
            {
                using (RegistryKey capKey = Registry.CurrentUser.CreateSubKey(@"Software\Rust Pdf\Capabilities"))
                {
                    if (capKey != null)
                    {
                        capKey.SetValue("ApplicationName", AppName, RegistryValueKind.String);
                        capKey.SetValue("ApplicationDescription", "Native Windows 11 DirectX/wgpu Rust Pdf with GPU shaders, crash-safe sandboxing, interactive forms, true redaction, OCR, XP-Pen stylus & Mica chrome.", RegistryValueKind.String);
                        capKey.SetValue("ApplicationIcon", "\"" + icoPath + "\",0", RegistryValueKind.String);
                    }
                }

                using (RegistryKey faKey = Registry.CurrentUser.CreateSubKey(@"Software\Rust Pdf\Capabilities\FileAssociations"))
                {
                    if (faKey != null)
                    {
                        faKey.SetValue(".pdf", ProgId, RegistryValueKind.String);
                    }
                }

                using (RegistryKey regApps = Registry.CurrentUser.CreateSubKey(@"Software\RegisteredApplications"))
                {
                    if (regApps != null)
                    {
                        regApps.SetValue(AppName, @"Software\Rust Pdf\Capabilities", RegistryValueKind.String);
                    }
                }

                using (RegistryKey progKey = Registry.CurrentUser.CreateSubKey(@"Software\Classes\" + ProgId))
                {
                    if (progKey != null)
                    {
                        progKey.SetValue("", "PDF Document", RegistryValueKind.String);
                        progKey.SetValue("FriendlyTypeName", "PDF Document", RegistryValueKind.String);
                    }
                }

                using (RegistryKey iconKey = Registry.CurrentUser.CreateSubKey(@"Software\Classes\" + ProgId + @"\DefaultIcon"))
                {
                    if (iconKey != null)
                    {
                        iconKey.SetValue("", "\"" + icoPath + "\",0", RegistryValueKind.String);
                    }
                }

                using (RegistryKey openKey = Registry.CurrentUser.CreateSubKey(@"Software\Classes\" + ProgId + @"\shell\open"))
                {
                    if (openKey != null)
                    {
                        openKey.SetValue("FriendlyAppName", AppName, RegistryValueKind.String);
                        openKey.SetValue("Icon", "\"" + icoPath + "\",0", RegistryValueKind.String);
                    }
                }

                using (RegistryKey cmdKey = Registry.CurrentUser.CreateSubKey(@"Software\Classes\" + ProgId + @"\shell\open\command"))
                {
                    if (cmdKey != null)
                    {
                        cmdKey.SetValue("", "\"" + exePath + "\" \"%1\"", RegistryValueKind.String);
                    }
                }

                using (RegistryKey owKey = Registry.CurrentUser.CreateSubKey(@"Software\Classes\.pdf\OpenWithProgids"))
                {
                    if (owKey != null)
                    {
                        owKey.SetValue(ProgId, "", RegistryValueKind.String);
                    }
                }

                using (RegistryKey appClass = Registry.CurrentUser.CreateSubKey(@"Software\Classes\Applications\Rust Pdf.exe"))
                {
                    if (appClass != null)
                    {
                        appClass.SetValue("FriendlyAppName", AppName, RegistryValueKind.String);
                    }
                }

                using (RegistryKey appClassIcon = Registry.CurrentUser.CreateSubKey(@"Software\Classes\Applications\Rust Pdf.exe\DefaultIcon"))
                {
                    if (appClassIcon != null)
                    {
                        appClassIcon.SetValue("", "\"" + icoPath + "\",0", RegistryValueKind.String);
                    }
                }

                using (RegistryKey appSupported = Registry.CurrentUser.CreateSubKey(@"Software\Classes\Applications\Rust Pdf.exe\SupportedTypes"))
                {
                    if (appSupported != null)
                    {
                        appSupported.SetValue(".pdf", "", RegistryValueKind.String);
                    }
                }

                using (RegistryKey appCmd = Registry.CurrentUser.CreateSubKey(@"Software\Classes\Applications\Rust Pdf.exe\shell\open\command"))
                {
                    if (appCmd != null)
                    {
                        appCmd.SetValue("", "\"" + exePath + "\" \"%1\"", RegistryValueKind.String);
                    }
                }
            }

            using (RegistryKey appPaths = Registry.CurrentUser.CreateSubKey(@"Software\Microsoft\Windows\CurrentVersion\App Paths\Rust Pdf.exe"))
            {
                if (appPaths != null)
                {
                    appPaths.SetValue("", exePath, RegistryValueKind.String);
                    appPaths.SetValue("Path", installDir, RegistryValueKind.String);
                }
            }

            // Register in Windows Settings -> Apps -> Installed apps
            using (RegistryKey uninst = Registry.CurrentUser.CreateSubKey(UninstallRegSubKey))
            {
                if (uninst != null)
                {
                    uninst.SetValue("DisplayName", AppName, RegistryValueKind.String);
                    uninst.SetValue("DisplayVersion", AppVersion, RegistryValueKind.String);
                    uninst.SetValue("Publisher", Publisher, RegistryValueKind.String);
                    uninst.SetValue("DisplayIcon", "\"" + icoPath + "\",0", RegistryValueKind.String);
                    uninst.SetValue("InstallLocation", installDir, RegistryValueKind.String);
                    uninst.SetValue("InstallDate", DateTime.Now.ToString("yyyyMMdd"), RegistryValueKind.String);
                    uninst.SetValue("UninstallString", "\"" + uninstallerPath + "\"", RegistryValueKind.String);
                    uninst.SetValue("QuietUninstallString", "\"" + uninstallerPath + "\" --silent", RegistryValueKind.String);
                    uninst.SetValue("NoModify", 1, RegistryValueKind.DWord);
                    uninst.SetValue("NoRepair", 1, RegistryValueKind.DWord);
                    int sizeKb = (int)Math.Max(1024L, installedBytes / 1024L);
                    uninst.SetValue("EstimatedSize", sizeKb, RegistryValueKind.DWord);
                }
            }

            NativeMethods.SHChangeNotify(0x08000000, 0, IntPtr.Zero, IntPtr.Zero);
        }

        public static void RunUninstaller(string installDir, bool silent)
        {
            string currentExe = Application.ExecutablePath;
            if (string.IsNullOrEmpty(installDir))
            {
                using (RegistryKey uninst = Registry.CurrentUser.OpenSubKey(UninstallRegSubKey, false))
                {
                    if (uninst != null)
                    {
                        object loc = uninst.GetValue("InstallLocation");
                        if (loc != null)
                        {
                            installDir = loc.ToString();
                        }
                    }
                }
            }

            if (string.IsNullOrEmpty(installDir))
            {
                installDir = Path.GetDirectoryName(currentExe);
            }

            // If running from inside the folder we are about to delete, relaunch from %TEMP%
            string fullCurrentDir = Path.GetFullPath(Path.GetDirectoryName(currentExe)).TrimEnd(Path.DirectorySeparatorChar);
            string fullTargetDir = Path.GetFullPath(installDir).TrimEnd(Path.DirectorySeparatorChar);
            if (string.Equals(fullCurrentDir, fullTargetDir, StringComparison.OrdinalIgnoreCase))
            {
                string tempExe = Path.Combine(Path.GetTempPath(), "PdfReader_Uninstall_" + Guid.NewGuid().ToString("N") + ".exe");
                File.Copy(currentExe, tempExe, true);
                string args = "--run-uninstall \"" + fullTargetDir + "\"" + (silent ? " --silent" : "");
                ProcessStartInfo psi = new ProcessStartInfo(tempExe, args);
                psi.UseShellExecute = false;
                Process.Start(psi);
                return;
            }

            PerformUninstallFromTemp(fullTargetDir, silent, false);
        }

        public static void PerformUninstallFromTemp(string installDir, bool silent, bool deleteSelf)
        {
            if (!silent)
            {
                DialogResult confirm = MessageBox.Show(
                    "Are you sure you want to completely remove PDF Reader from your computer?",
                    "Uninstall PDF Reader",
                    MessageBoxButtons.YesNo,
                    MessageBoxIcon.Question);
                if (confirm != DialogResult.Yes)
                {
                    if (deleteSelf)
                    {
                        ScheduleSelfDelete(Application.ExecutablePath);
                    }
                    return;
                }
            }

            StopRunningAppInstances();

            // Remove shortcuts
            TryDeleteFile(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), "Rust Pdf.lnk"));
            TryDeleteFile(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), "Rust Pdf.lnk"));
            TryDeleteFile(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), "Rust PDF Reader.lnk"));
            TryDeleteFile(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), "Rust PDF Reader.lnk"));
            TryDeleteFile(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), "PDF Reader.lnk"));
            TryDeleteFile(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), "PDF Reader.lnk"));

            // Remove HKCU registrations
            TryDeleteSubKeyTree(@"Software\Rust Pdf");
            TryDeleteSubKeyTree(@"Software\Rust PDF Reader");
            TryDeleteSubKeyTree(@"Software\Classes\" + ProgId);
            TryDeleteSubKeyTree(@"Software\Classes\Applications\Rust Pdf.exe");
            TryDeleteSubKeyTree(@"Software\Classes\Applications\Rust PDF Reader.exe");
            TryDeleteSubKeyTree(@"Software\Microsoft\Windows\CurrentVersion\App Paths\Rust Pdf.exe");
            TryDeleteSubKeyTree(@"Software\Microsoft\Windows\CurrentVersion\App Paths\Rust PDF Reader.exe");
            TryDeleteSubKeyTree(UninstallRegSubKey);

            try
            {
                using (RegistryKey regApps = Registry.CurrentUser.OpenSubKey(@"Software\RegisteredApplications", true))
                {
                    if (regApps != null)
                    {
                        regApps.DeleteValue(AppName, false);
                    }
                }
            }
            catch { }

            try
            {
                using (RegistryKey owKey = Registry.CurrentUser.OpenSubKey(@"Software\Classes\.pdf\OpenWithProgids", true))
                {
                    if (owKey != null)
                    {
                        owKey.DeleteValue(ProgId, false);
                    }
                }
            }
            catch { }

            // Delete installed files
            if (!string.IsNullOrEmpty(installDir) && Directory.Exists(installDir))
            {
                for (int attempt = 0; attempt < 5; attempt++)
                {
                    try
                    {
                        Directory.Delete(installDir, true);
                        break;
                    }
                    catch
                    {
                        Thread.Sleep(300);
                    }
                }
            }

            NativeMethods.SHChangeNotify(0x08000000, 0, IntPtr.Zero, IntPtr.Zero);

            if (!silent)
            {
                MessageBox.Show(
                    "PDF Reader has been uninstalled from your computer.",
                    "Uninstall PDF Reader",
                    MessageBoxButtons.OK,
                    MessageBoxIcon.Information);
            }

            if (deleteSelf)
            {
                ScheduleSelfDelete(Application.ExecutablePath);
            }
        }

        private static void TryDeleteFile(string path)
        {
            try
            {
                if (File.Exists(path))
                {
                    File.Delete(path);
                }
            }
            catch { }
        }

        private static void TryDeleteSubKeyTree(string subKey)
        {
            try
            {
                Registry.CurrentUser.DeleteSubKeyTree(subKey, false);
            }
            catch { }
        }

        private static void ScheduleSelfDelete(string exePath)
        {
            try
            {
                ProcessStartInfo psi = new ProcessStartInfo(
                    "cmd.exe",
                    "/c ping 127.0.0.1 -n 2 > nul & del /f /q \"" + exePath + "\"");
                psi.CreateNoWindow = true;
                psi.UseShellExecute = false;
                psi.WindowStyle = ProcessWindowStyle.Hidden;
                Process.Start(psi);
            }
            catch { }
        }
    }

#if !UNINSTALLER_ONLY
    internal sealed class SetupWizardForm : Form
    {
        private readonly TextBox _pathBox;
        private readonly Button _browseButton;
        private readonly CheckBox _desktopCheck;
        private readonly CheckBox _startMenuCheck;
        private readonly CheckBox _openWithCheck;
        private readonly CheckBox _launchCheck;
        private readonly Label _statusLabel;
        private readonly ProgressBar _progressBar;
        private readonly Button _installButton;
        private readonly Button _cancelButton;
        private Image _logoImage;
        private bool _installing;
        private bool _finished;

        public SetupWizardForm(string initialDir)
        {
            Text = "PDF Reader Setup";
            AutoScaleDimensions = new SizeF(96F, 96F);
            AutoScaleMode = AutoScaleMode.Dpi;
            ClientSize = new Size(540, 420);
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MaximizeBox = false;
            StartPosition = FormStartPosition.CenterScreen;
            BackColor = Color.FromArgb(246, 247, 249);
            Font = new Font("Segoe UI", 9.5F, FontStyle.Regular);

            try
            {
                Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath);
            }
            catch { }

            LoadLogoImage();

            // Header Banner
            Panel headerPanel = new Panel();
            headerPanel.Dock = DockStyle.Top;
            headerPanel.Height = 88;
            headerPanel.BackColor = Color.White;

            PictureBox logoBox = new PictureBox();
            logoBox.Location = new Point(24, 18);
            logoBox.Size = new Size(52, 52);
            logoBox.SizeMode = PictureBoxSizeMode.Zoom;
            if (_logoImage != null)
            {
                logoBox.Image = _logoImage;
            }
            headerPanel.Controls.Add(logoBox);

            Label titleLabel = new Label();
            titleLabel.Text = "Install Rust Pdf";
            titleLabel.Font = new Font("Segoe UI Semibold", 15F, FontStyle.Bold);
            titleLabel.ForeColor = Color.FromArgb(24, 24, 27);
            titleLabel.AutoSize = true;
            titleLabel.Location = new Point(90, 18);
            headerPanel.Controls.Add(titleLabel);

            Label subLabel = new Label();
            subLabel.Text = "Version " + InstallerEngine.AppVersion + " (64-bit)  ·  Rust + PDFium · XP-Pen Stylus & Touch";
            subLabel.Font = new Font("Segoe UI", 9.25F, FontStyle.Regular);
            subLabel.ForeColor = Color.FromArgb(95, 99, 104);
            subLabel.AutoSize = true;
            subLabel.Location = new Point(92, 50);
            headerPanel.Controls.Add(subLabel);

            Panel headerDivider = new Panel();
            headerDivider.Dock = DockStyle.Bottom;
            headerDivider.Height = 1;
            headerDivider.BackColor = Color.FromArgb(226, 229, 233);
            headerPanel.Controls.Add(headerDivider);

            Controls.Add(headerPanel);

            // Body Content
            Label folderLabel = new Label();
            folderLabel.Text = "Destination folder:";
            folderLabel.Font = new Font("Segoe UI Semibold", 9.5F, FontStyle.Bold);
            folderLabel.ForeColor = Color.FromArgb(32, 33, 36);
            folderLabel.AutoSize = true;
            folderLabel.Location = new Point(26, 108);
            Controls.Add(folderLabel);

            _pathBox = new TextBox();
            _pathBox.Text = initialDir;
            _pathBox.Location = new Point(26, 132);
            _pathBox.Size = new Size(396, 27);
            Controls.Add(_pathBox);

            _browseButton = new Button();
            _browseButton.Text = "Browse...";
            _browseButton.Location = new Point(430, 130);
            _browseButton.Size = new Size(84, 29);
            _browseButton.FlatStyle = FlatStyle.System;
            _browseButton.Click += OnBrowseClick;
            Controls.Add(_browseButton);

            _desktopCheck = new CheckBox();
            _desktopCheck.Text = "Create a Desktop shortcut";
            _desktopCheck.Checked = true;
            _desktopCheck.AutoSize = true;
            _desktopCheck.Location = new Point(28, 176);
            Controls.Add(_desktopCheck);

            _startMenuCheck = new CheckBox();
            _startMenuCheck.Text = "Create a Windows Start Menu shortcut (pin to Start / Taskbar)";
            _startMenuCheck.Checked = true;
            _startMenuCheck.AutoSize = true;
            _startMenuCheck.Location = new Point(28, 204);
            Controls.Add(_startMenuCheck);

            _openWithCheck = new CheckBox();
            _openWithCheck.Text = "Register in Windows \"Open with\" and Default Apps for .pdf files";
            _openWithCheck.Checked = true;
            _openWithCheck.AutoSize = true;
            _openWithCheck.Location = new Point(28, 232);
            Controls.Add(_openWithCheck);

            _launchCheck = new CheckBox();
            _launchCheck.Text = "Launch Rust Pdf when setup finishes";
            _launchCheck.Checked = true;
            _launchCheck.AutoSize = true;
            _launchCheck.Location = new Point(28, 260);
            Controls.Add(_launchCheck);

            _statusLabel = new Label();
            _statusLabel.Text = "Ready to install self-contained Rust Pdf v3.0 (no additional runtimes required).";
            _statusLabel.ForeColor = Color.FromArgb(80, 84, 90);
            _statusLabel.AutoEllipsis = true;
            _statusLabel.Location = new Point(26, 302);
            _statusLabel.Size = new Size(488, 20);
            Controls.Add(_statusLabel);

            _progressBar = new ProgressBar();
            _progressBar.Location = new Point(26, 326);
            _progressBar.Size = new Size(488, 18);
            _progressBar.Minimum = 0;
            _progressBar.Maximum = 100;
            _progressBar.Value = 0;
            Controls.Add(_progressBar);

            // Footer Bar
            Panel footerPanel = new Panel();
            footerPanel.Dock = DockStyle.Bottom;
            footerPanel.Height = 60;
            footerPanel.BackColor = Color.White;

            Panel footerDivider = new Panel();
            footerDivider.Dock = DockStyle.Top;
            footerDivider.Height = 1;
            footerDivider.BackColor = Color.FromArgb(226, 229, 233);
            footerPanel.Controls.Add(footerDivider);

            _installButton = new Button();
            _installButton.Text = "Install";
            _installButton.Font = new Font("Segoe UI Semibold", 9.5F, FontStyle.Bold);
            _installButton.BackColor = Color.FromArgb(0, 107, 118);
            _installButton.ForeColor = Color.White;
            _installButton.FlatStyle = FlatStyle.Flat;
            _installButton.FlatAppearance.BorderSize = 0;
            _installButton.Size = new Size(106, 34);
            _installButton.Location = new Point(312, 13);
            _installButton.Cursor = Cursors.Hand;
            _installButton.Click += OnInstallClick;
            footerPanel.Controls.Add(_installButton);

            _cancelButton = new Button();
            _cancelButton.Text = "Cancel";
            _cancelButton.Size = new Size(90, 34);
            _cancelButton.Location = new Point(426, 13);
            _cancelButton.FlatStyle = FlatStyle.System;
            _cancelButton.Click += OnCancelClick;
            footerPanel.Controls.Add(_cancelButton);

            Controls.Add(footerPanel);
            AcceptButton = _installButton;
        }

        private void LoadLogoImage()
        {
            try
            {
                Stream s = Assembly.GetExecutingAssembly().GetManifestResourceStream("PdfReader.Logo.png");
                if (s != null)
                {
                    _logoImage = Image.FromStream(s);
                }
                else if (Icon != null)
                {
                    _logoImage = Icon.ToBitmap();
                }
            }
            catch { }
        }

        private void OnBrowseClick(object sender, EventArgs e)
        {
            using (FolderBrowserDialog dlg = new FolderBrowserDialog())
            {
                dlg.Description = "Choose where to install PDF Reader:";
                dlg.SelectedPath = _pathBox.Text;
                if (dlg.ShowDialog(this) == DialogResult.OK && !string.IsNullOrWhiteSpace(dlg.SelectedPath))
                {
                    string chosen = dlg.SelectedPath;
                    if (!chosen.EndsWith("PDF Reader", StringComparison.OrdinalIgnoreCase))
                    {
                        chosen = Path.Combine(chosen, "PDF Reader");
                    }
                    _pathBox.Text = chosen;
                }
            }
        }

        private void OnCancelClick(object sender, EventArgs e)
        {
            if (_installing)
            {
                return;
            }
            Close();
        }

        protected override void OnFormClosing(FormClosingEventArgs e)
        {
            if (_installing)
            {
                e.Cancel = true;
                return;
            }
            base.OnFormClosing(e);
        }

        private void OnInstallClick(object sender, EventArgs e)
        {
            if (_finished)
            {
                if (_launchCheck.Checked)
                {
                    TryLaunchInstalledApp(_pathBox.Text.Trim());
                }
                Close();
                return;
            }

            string targetDir = _pathBox.Text.Trim();
            if (string.IsNullOrEmpty(targetDir))
            {
                MessageBox.Show(this, "Please select a valid installation folder.", "PDF Reader Setup", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                return;
            }

            _installing = true;
            _pathBox.Enabled = false;
            _browseButton.Enabled = false;
            _desktopCheck.Enabled = false;
            _startMenuCheck.Enabled = false;
            _openWithCheck.Enabled = false;
            _installButton.Enabled = false;
            _cancelButton.Enabled = false;

            bool makeDesktop = _desktopCheck.Checked;
            bool makeStartMenu = _startMenuCheck.Checked;
            bool regOpenWith = _openWithCheck.Checked;

            Thread worker = new Thread(delegate()
            {
                try
                {
                    ReportProgress(3, "Closing running PDF Reader instances...");
                    InstallerEngine.StopRunningAppInstances();

                    long totalBytes = InstallerEngine.ExtractPayload(targetDir, ReportProgress);

                    ReportProgress(93, "Configuring Windows shortcuts & file associations...");
                    InstallerEngine.RegisterWindowsIntegration(targetDir, totalBytes, makeDesktop, makeStartMenu, regOpenWith);

                    ReportProgress(100, "PDF Reader has been installed successfully!");
                    BeginInvoke((MethodInvoker)delegate()
                    {
                        _installing = false;
                        _finished = true;
                        _installButton.Text = "Finish";
                        _installButton.Enabled = true;
                        _installButton.Focus();
                    });
                }
                catch (Exception ex)
                {
                    BeginInvoke((MethodInvoker)delegate()
                    {
                        _installing = false;
                        _pathBox.Enabled = true;
                        _browseButton.Enabled = true;
                        _desktopCheck.Enabled = true;
                        _startMenuCheck.Enabled = true;
                        _openWithCheck.Enabled = true;
                        _installButton.Enabled = true;
                        _cancelButton.Enabled = true;
                        _statusLabel.Text = "Installation failed.";
                        MessageBox.Show(this, "Setup failed:\n\n" + ex.Message, "PDF Reader Setup", MessageBoxButtons.OK, MessageBoxIcon.Error);
                    });
                }
            });
            worker.IsBackground = true;
            worker.Start();
        }

        private void ReportProgress(int percent, string message)
        {
            if (IsDisposed)
            {
                return;
            }
            try
            {
                BeginInvoke((MethodInvoker)delegate()
                {
                    _progressBar.Value = Math.Max(0, Math.Min(100, percent));
                    _statusLabel.Text = message;
                });
            }
            catch { }
        }

        public static void TryLaunchInstalledApp(string installDir)
        {
            try
            {
                string exePath = Path.Combine(installDir, InstallerEngine.ExeName);
                if (File.Exists(exePath))
                {
                    ProcessStartInfo psi = new ProcessStartInfo(exePath);
                    psi.WorkingDirectory = installDir;
                    psi.UseShellExecute = true;
                    Process.Start(psi);
                }
            }
            catch { }
        }
    }
#endif

    internal static class Program
    {
        [STAThread]
        public static int Main(string[] args)
        {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);

            bool silent = false;
            bool noRegister = false;
            bool noLaunch = false;
            bool uninstall = false;
            bool runUninstallFromTemp = false;
            string customDir = null;

            for (int i = 0; i < args.Length; i++)
            {
                string a = args[i];
                if (string.Equals(a, "--silent", StringComparison.OrdinalIgnoreCase) ||
                    string.Equals(a, "/S", StringComparison.OrdinalIgnoreCase) ||
                    string.Equals(a, "/quiet", StringComparison.OrdinalIgnoreCase))
                {
                    silent = true;
                }
                else if (string.Equals(a, "--no-register", StringComparison.OrdinalIgnoreCase))
                {
                    noRegister = true;
                }
                else if (string.Equals(a, "--no-launch", StringComparison.OrdinalIgnoreCase))
                {
                    noLaunch = true;
                }
                else if (string.Equals(a, "--uninstall", StringComparison.OrdinalIgnoreCase))
                {
                    uninstall = true;
                }
                else if (string.Equals(a, "--run-uninstall", StringComparison.OrdinalIgnoreCase) && i + 1 < args.Length)
                {
                    runUninstallFromTemp = true;
                    customDir = args[++i];
                }
                else if (string.Equals(a, "--dir", StringComparison.OrdinalIgnoreCase) && i + 1 < args.Length)
                {
                    customDir = args[++i];
                }
            }

            if (runUninstallFromTemp)
            {
                InstallerEngine.PerformUninstallFromTemp(customDir, silent, true);
                return 0;
            }

#if UNINSTALLER_ONLY
            if (noRegister || noLaunch || uninstall)
            {
                // Accepted CLI flags in shared argument parser
            }
            InstallerEngine.RunUninstaller(customDir, silent);
            return 0;
#else
            if (uninstall)
            {
                InstallerEngine.RunUninstaller(customDir, silent);
                return 0;
            }

            string targetDir = string.IsNullOrWhiteSpace(customDir)
                ? InstallerEngine.GetDefaultInstallDir()
                : Path.GetFullPath(customDir);

            if (silent)
            {
                try
                {
                    InstallerEngine.StopRunningAppInstances();
                    long bytes = InstallerEngine.ExtractPayload(targetDir, null);
                    if (!noRegister)
                    {
                        InstallerEngine.RegisterWindowsIntegration(targetDir, bytes, true, true, true);
                    }
                    if (!noLaunch && !noRegister)
                    {
                        SetupWizardForm.TryLaunchInstalledApp(targetDir);
                    }
                    return 0;
                }
                catch (Exception ex)
                {
                    Console.Error.WriteLine("PDF Reader silent install failed: " + ex);
                    return 1;
                }
            }

            Application.Run(new SetupWizardForm(targetDir));
            return 0;
#endif
        }
    }
}
