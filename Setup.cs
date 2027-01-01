using System;
using System.IO;
using System.Diagnostics;
using System.Reflection;
using System.Windows.Forms;
using Microsoft.Win32;
class Setup {
 const string Name="LiteCodexGateway", Key=@"Software\Microsoft\Windows\CurrentVersion\Uninstall\LiteCodexGateway";
 static string Dir=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"Programs",Name), Exe=Path.Combine(Dir,Name+".exe"), Link=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs),Name+".lnk");
 static bool Ask(string msg){return MessageBox.Show(msg,Name,MessageBoxButtons.YesNo,MessageBoxIcon.Question)==DialogResult.Yes;}
 [STAThread] static void Main(string[] args){try{
 bool remove=args.Length>0&&args[0]=="/uninstall";
 if(remove&&File.Exists(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile),".codex","litecodexgateway-original.json"))){MessageBox.Show("请先打开网关解除 Codex 接管，再退出托盘程序并卸载。",Name);return;}
 if(Process.GetProcessesByName(Name).Length>0){MessageBox.Show("请先右键托盘图标退出 LiteCodexGateway。",Name);return;}
 bool upgrade=File.Exists(Exe);
 if(!Ask(remove?"卸载应用并保留用户配置和统计？":(upgrade?"覆盖更新到 LiteCodexGateway 2.0.1，保留磁贴、密钥和统计？":"安装 LiteCodexGateway 2.0.1 到当前用户目录？")+"\n\n"+Dir+"\n\n将创建开始菜单快捷方式。"))return;
 string setup=Path.Combine(Dir,"Setup.exe");
 if(remove){using(var k=Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run",true)){if(k!=null&&((k.GetValue(Name) as string)??"").Contains(Exe))k.DeleteValue(Name,false);}
 File.Delete(Link);File.Delete(Exe);File.Delete(Path.Combine(Dir,"WebView2Loader.dll"));Registry.CurrentUser.DeleteSubKeyTree(Key,false);
 var proc=new ProcessStartInfo("powershell.exe","-NoProfile -NonInteractive -Command \"Wait-Process -Id "+Process.GetCurrentProcess().Id+" -ErrorAction SilentlyContinue; Remove-Item -LiteralPath (Join-Path $env:LOCALAPPDATA 'Programs\\LiteCodexGateway\\Setup.exe') -Force\"");proc.UseShellExecute=false;proc.CreateNoWindow=true;proc.WindowStyle=ProcessWindowStyle.Hidden;Process.Start(proc);return;}
 Directory.CreateDirectory(Dir);foreach(string n in new[]{Name+".exe","WebView2Loader.dll"})using(var input=Assembly.GetExecutingAssembly().GetManifestResourceStream(n))using(var f=File.Create(Path.Combine(Dir,n))){input.CopyTo(f);}
 if(!string.Equals(Application.ExecutablePath,setup,StringComparison.OrdinalIgnoreCase))File.Copy(Application.ExecutablePath,setup,true);
 dynamic shell=Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));dynamic l=shell.CreateShortcut(Link);l.TargetPath=Exe;l.WorkingDirectory=Dir;l.Save();
 using(var k=Registry.CurrentUser.CreateSubKey(Key)){k.SetValue("DisplayName",Name);k.SetValue("DisplayVersion","2.0.1");k.SetValue("DisplayIcon",Exe);k.SetValue("InstallLocation",Dir);k.SetValue("UninstallString","\""+setup+"\" /uninstall");}
 if(Ask("安装完成。现在打开 LiteCodexGateway？"))Process.Start(Exe);
 }catch(Exception e){MessageBox.Show(e.Message,Name,MessageBoxButtons.OK,MessageBoxIcon.Error);Environment.ExitCode=1;}}
}
