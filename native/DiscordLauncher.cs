using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Management;
using System.Net;
using System.Net.Http;
using System.Net.Sockets;
using System.Reflection;
using System.Text.RegularExpressions;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using Microsoft.Win32;

namespace DiscordQuestStudio
{
	public static class DiscordLauncher
	{
		private const int PreferredDebugPort = 9222;
		private static readonly string[] DiscordImageNames =
		{
			"Discord.exe",
			"DiscordPTB.exe",
			"DiscordCanary.exe",
			"Update.exe",
			"updater_bootstrap.exe"
		};

		private static readonly HttpClient Http = new HttpClient(new HttpClientHandler { UseProxy = false })
		{
			Timeout = TimeSpan.FromSeconds(4)
		};

		public static bool IsDiscordPageTarget(DebugTarget t)
		{
			if (t == null || t.Type != "page" || string.IsNullOrEmpty(t.Url)) return false;
			return t.Url.IndexOf("discord.com", StringComparison.OrdinalIgnoreCase) >= 0
				|| t.Url.IndexOf("discordapp.com", StringComparison.OrdinalIgnoreCase) >= 0;
		}

		public static DebugTarget SelectBestDiscordPage(List<DebugTarget> targets)
		{
			if (targets == null) return null;
			var preferred = targets.FirstOrDefault(t => IsDiscordPageTarget(t) && (
				t.Url.IndexOf("/channels", StringComparison.OrdinalIgnoreCase) >= 0 ||
				t.Url.IndexOf("/app", StringComparison.OrdinalIgnoreCase) >= 0 ||
				t.Url.IndexOf("/quest", StringComparison.OrdinalIgnoreCase) >= 0 ||
				t.Url.IndexOf("/login", StringComparison.OrdinalIgnoreCase) >= 0 ||
				t.Url.IndexOf("/activate", StringComparison.OrdinalIgnoreCase) >= 0));
			return preferred ?? targets.FirstOrDefault(IsDiscordPageTarget);
		}

		public static async Task<List<DebugTarget>> GetDebugTargetsAsync(int port)
		{
			string json = null;
			bool tryLocalhost = false;
			try
			{
				json = await Http.GetStringAsync("http://127.0.0.1:" + port + "/json").ConfigureAwait(false);
			}
			catch
			{
				tryLocalhost = true;
			}
			if (tryLocalhost)
			{
				json = await Http.GetStringAsync("http://localhost:" + port + "/json").ConfigureAwait(false);
			}

			var serializer = new JavaScriptSerializer();
			var rawList = serializer.Deserialize<List<Dictionary<string, object>>>(json) ?? new List<Dictionary<string, object>>();
			var result = new List<DebugTarget>();
			foreach (var item in rawList)
			{
				object typeObj, urlObj, wsObj;
				item.TryGetValue("type", out typeObj);
				item.TryGetValue("url", out urlObj);
				item.TryGetValue("webSocketDebuggerUrl", out wsObj);
				result.Add(new DebugTarget
				{
					Type = typeObj as string,
					Url = urlObj as string,
					WebSocketDebuggerUrl = wsObj as string
				});
			}
			return result;
		}

		private static bool IsPortFree(int port)
		{
			TcpListener listener = null;
			try
			{
				listener = new TcpListener(IPAddress.Loopback, port);
				listener.Start();
				return true;
			}
			catch
			{
				return false;
			}
			finally
			{
				try { if (listener != null) listener.Stop(); } catch { }
			}
		}

		private static int ChooseFreeDebugPort(Action<string, string> onLog)
		{
			if (IsPortFree(PreferredDebugPort))
			{
				return PreferredDebugPort;
			}
			var listener = new TcpListener(IPAddress.Loopback, 0);
			listener.Start();
			int freePort = ((IPEndPoint)listener.LocalEndpoint).Port;
			listener.Stop();
			if (onLog != null)
			{
				onLog("BOOT", "Port 9222 is busy; using free port " + freePort + " instead.");
			}
			return freePort;
		}

		private static void DetectRunningDiscordInfo(out List<string> paths, out int? debugPort)
		{
			paths = new List<string>();
			debugPort = null;
			try
			{
				using (var searcher = new ManagementObjectSearcher(
					"SELECT ExecutablePath, CommandLine FROM Win32_Process WHERE Name='Discord.exe' OR Name='DiscordPTB.exe' OR Name='DiscordCanary.exe'"))
				{
					foreach (ManagementObject obj in searcher.Get())
					{
						var exePath = obj["ExecutablePath"] as string;
						if (!string.IsNullOrEmpty(exePath) && File.Exists(exePath) && !paths.Contains(exePath))
						{
							paths.Add(exePath);
						}
						var cmd = obj["CommandLine"] as string ?? "";
						var m = Regex.Match(cmd, @"--remote-debugging-port=(\d+)", RegexOptions.IgnoreCase);
						int parsed;
						if (m.Success && !debugPort.HasValue && int.TryParse(m.Groups[1].Value, out parsed))
						{
							debugPort = parsed;
						}
					}
				}
			}
			catch { }

			if (paths.Count == 0)
			{
				foreach (var procName in new[] { "Discord", "DiscordPTB", "DiscordCanary" })
				{
					try
					{
						foreach (var p in Process.GetProcessesByName(procName))
						{
							try
							{
								var exePath = p.MainModule != null ? p.MainModule.FileName : null;
								if (!string.IsNullOrEmpty(exePath) && File.Exists(exePath) && !paths.Contains(exePath))
								{
									paths.Add(exePath);
								}
							}
							catch { }
							finally
							{
								try { p.Dispose(); } catch { }
							}
						}
					}
					catch { }
				}
			}
		}

		private static bool IsProcessAlive(string procName)
		{
			try
			{
				return Process.GetProcessesByName(procName).Length > 0;
			}
			catch
			{
				return false;
			}
		}

		private static List<string> GetAliveDiscordImages()
		{
			var alive = new List<string>();
			foreach (var img in DiscordImageNames)
			{
				var procName = Path.GetFileNameWithoutExtension(img);
				if (IsProcessAlive(procName))
				{
					alive.Add(img);
				}
			}
			return alive;
		}

		private static bool TryKillViaDotNet(bool closeMainWindowFirst)
		{
			bool anyProtected = false;
			var allProcs = new List<Process>();
			foreach (var img in DiscordImageNames)
			{
				var procName = Path.GetFileNameWithoutExtension(img);
				try
				{
					allProcs.AddRange(Process.GetProcessesByName(procName));
				}
				catch { }
			}

			if (closeMainWindowFirst)
			{
				foreach (var p in allProcs)
				{
					try
					{
						if (p.MainWindowHandle != IntPtr.Zero) p.CloseMainWindow();
					}
					catch { }
				}
			}

			foreach (var p in allProcs)
			{
				try
				{
					if (!p.HasExited)
					{
						p.Kill();
						p.WaitForExit(1500);
					}
				}
				catch (Win32Exception ex)
				{
					if (ex.NativeErrorCode == 5) anyProtected = true;
				}
				catch (UnauthorizedAccessException)
				{
					anyProtected = true;
				}
				catch { }
				finally
				{
					try { p.Dispose(); } catch { }
				}
			}
			return anyProtected;
		}

		private static bool RunTaskkill(IEnumerable<string> images, bool includeTree, bool elevated)
		{
			string taskkillPath = Path.Combine(Environment.SystemDirectory, "taskkill.exe");
			if (!File.Exists(taskkillPath)) taskkillPath = "taskkill.exe";
			var imgArgs = string.Join(" ", images.Select(i => "/IM \"" + i + "\""));
			var args = (includeTree ? "/F /T " : "/F ") + imgArgs;

			var psi = new ProcessStartInfo
			{
				FileName = taskkillPath,
				Arguments = args,
				UseShellExecute = elevated,
				CreateNoWindow = !elevated,
				WindowStyle = ProcessWindowStyle.Hidden
			};
			if (elevated)
			{
				psi.Verb = "runas";
			}

			try
			{
				using (var proc = Process.Start(psi))
				{
					if (proc != null) proc.WaitForExit(15000);
				}
				return true;
			}
			catch
			{
				return false;
			}
		}

		private static async Task KillAllDiscordProcessesAsync(Action<string, string> onLog)
		{
			var alive = GetAliveDiscordImages();
			if (alive.Count == 0) return;

			// 1. Direct .NET Process.Kill (works cleanly without taskkill.exe or cmd.exe)
			bool hadAccessDenied = TryKillViaDotNet(true);
			for (int i = 0; i < 6; i++)
			{
				await Task.Delay(350).ConfigureAwait(false);
				alive = GetAliveDiscordImages();
				if (alive.Count == 0)
				{
					await Task.Delay(1200).ConfigureAwait(false);
					return;
				}
				if (TryKillViaDotNet(false)) hadAccessDenied = true;
			}

			// 2. Non-elevated System32\taskkill fallback (handles lingering child helpers)
			if (!hadAccessDenied)
			{
				RunTaskkill(alive, false, false);
				RunTaskkill(alive, true, false);
				for (int i = 0; i < 5; i++)
				{
					await Task.Delay(400).ConfigureAwait(false);
					alive = GetAliveDiscordImages();
					if (alive.Count == 0)
					{
						await Task.Delay(1200).ConfigureAwait(false);
						return;
					}
				}
			}

			// 3. Elevated UAC prompt only if Discord is Administrator/protected
			if (onLog != null)
			{
				onLog("BOOT", "Discord needs Administrator approval to restart. Click Yes on UAC (or right-click Discord in bottom-right tray -> Quit Discord)...");
			}
			RunTaskkill(alive, true, true);
			for (int i = 0; i < 8; i++)
			{
				await Task.Delay(450).ConfigureAwait(false);
				alive = GetAliveDiscordImages();
				if (alive.Count == 0)
				{
					await Task.Delay(1200).ConfigureAwait(false);
					return;
				}
			}

			// 4. Wait up to 45s for manual tray quit so user does not need to click Reconnect
			if (onLog != null)
			{
				onLog("BOOT", "Please quit Discord manually: right-click Discord icon in the bottom-right system tray -> Quit Discord (auto-detecting...)");
			}
			for (int sec = 0; sec < 45; sec++)
			{
				await Task.Delay(1000).ConfigureAwait(false);
				alive = GetAliveDiscordImages();
				if (alive.Count == 0)
				{
					if (onLog != null) onLog("BOOT", "Discord closed. Launching Quest Studio debug bridge...");
					await Task.Delay(1200).ConfigureAwait(false);
					return;
				}
				if (sec % 5 == 4)
				{
					TryKillViaDotNet(false);
				}
			}

			throw new Exception("Discord (" + string.Join(", ", alive) + ") is still running. Right-click Discord in the bottom-right tray -> Quit Discord, then click Reconnect (↻).");
		}

		private static List<string> FindDiscordDirsFromRegistry()
		{
			var dirs = new List<string>();
			var roots = new[]
			{
				Tuple.Create(Registry.CurrentUser, @"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
				Tuple.Create(Registry.LocalMachine, @"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
				Tuple.Create(Registry.LocalMachine, @"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall")
			};

			foreach (var r in roots)
			{
				try
				{
					using (var uninstall = r.Item1.OpenSubKey(r.Item2))
					{
						if (uninstall == null) continue;
						foreach (var subName in uninstall.GetSubKeyNames())
						{
							if (!subName.StartsWith("Discord", StringComparison.OrdinalIgnoreCase)) continue;
							using (var sub = uninstall.OpenSubKey(subName))
							{
								if (sub == null) continue;
								var loc = sub.GetValue("InstallLocation") as string;
								if (string.IsNullOrEmpty(loc))
								{
									var icon = sub.GetValue("DisplayIcon") as string;
									if (!string.IsNullOrEmpty(icon))
									{
										var cleaned = icon.Trim('"', ' ').Split(',')[0];
										if (File.Exists(cleaned))
										{
											var parent = Path.GetDirectoryName(cleaned);
											if (parent != null && Path.GetFileName(parent).StartsWith("app-", StringComparison.OrdinalIgnoreCase))
												loc = Path.GetDirectoryName(parent);
											else
												loc = parent;
										}
									}
								}
								if (!string.IsNullOrEmpty(loc) && Directory.Exists(loc) && !dirs.Any(x => string.Equals(x, loc, StringComparison.OrdinalIgnoreCase)))
								{
									dirs.Add(loc);
								}
							}
						}
					}
				}
				catch { }
			}
			return dirs;
		}

		private static List<string> FindShortcutTargets()
		{
			var targets = new List<string>();
			try
			{
				var shellType = Type.GetTypeFromProgID("WScript.Shell");
				if (shellType == null) return targets;
				object shell = Activator.CreateInstance(shellType);

				var dirs = new[]
				{
					Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),
					Environment.GetFolderPath(Environment.SpecialFolder.CommonDesktopDirectory),
					Environment.GetFolderPath(Environment.SpecialFolder.StartMenu),
					Environment.GetFolderPath(Environment.SpecialFolder.CommonStartMenu)
				};

				foreach (var d in dirs)
				{
					if (string.IsNullOrEmpty(d) || !Directory.Exists(d)) continue;
					try
					{
						foreach (var lnk in Directory.GetFiles(d, "*Discord*.lnk", SearchOption.AllDirectories))
						{
							try
							{
								object sc = shellType.InvokeMember("CreateShortcut", BindingFlags.InvokeMethod, null, shell, new object[] { lnk });
								if (sc == null) continue;
								var targetPath = sc.GetType().InvokeMember("TargetPath", BindingFlags.GetProperty, null, sc, null) as string;
								if (!string.IsNullOrEmpty(targetPath) && File.Exists(targetPath) && !targets.Contains(targetPath))
								{
									targets.Add(targetPath);
								}
							}
							catch { }
						}
					}
					catch { }
				}
			}
			catch { }
			return targets;
		}

		private static string ReadNextVersionFromInstallState(string channelDir)
		{
			try
			{
				var toml = Path.Combine(channelDir, "install-state", "app.toml");
				if (!File.Exists(toml)) return null;
				var text = File.ReadAllText(toml);
				var m = Regex.Match(text, @"next\s*=\s*""([^""]+)""");
				return m.Success ? m.Groups[1].Value : null;
			}
			catch
			{
				return null;
			}
		}

		private static int[] ParseVersionNumbers(string appFolderName)
		{
			var matches = Regex.Matches(appFolderName, @"\d+");
			var list = new List<int>();
			foreach (Match m in matches)
			{
				int n;
				if (int.TryParse(m.Value, out n)) list.Add(n);
			}
			return list.ToArray();
		}

		private static int CompareVersionDesc(string a, string b)
		{
			var va = ParseVersionNumbers(a);
			var vb = ParseVersionNumbers(b);
			int max = Math.Max(va.Length, vb.Length);
			for (int i = 0; i < max; i++)
			{
				int na = i < va.Length ? va[i] : 0;
				int nb = i < vb.Length ? vb[i] : 0;
				if (na != nb) return nb.CompareTo(na);
			}
			return string.Compare(b, a, StringComparison.OrdinalIgnoreCase);
		}

		private static bool IsValidDiscordBinary(string path)
		{
			try
			{
				if (string.IsNullOrEmpty(path) || !File.Exists(path)) return false;
				return new FileInfo(path).Length > 100000;
			}
			catch
			{
				return false;
			}
		}

		private static void FindDiscordInstallations(
			List<string> runningPaths,
			out List<string> directExes,
			out List<Tuple<string, string>> updateLaunchers)
		{
			var localDirect = new List<string>();
			var localUpdates = new List<Tuple<string, string>>();

			Action<string> addDirect = (p) =>
			{
				if (IsValidDiscordBinary(p) && !localDirect.Any(x => string.Equals(x, p, StringComparison.OrdinalIgnoreCase)))
				{
					localDirect.Add(p);
				}
			};
			Action<string, string> addUpdate = (upd, exe) =>
			{
				if (!string.IsNullOrEmpty(upd) && File.Exists(upd) &&
					!localUpdates.Any(u => string.Equals(u.Item1, upd, StringComparison.OrdinalIgnoreCase) && string.Equals(u.Item2, exe, StringComparison.OrdinalIgnoreCase)))
				{
					localUpdates.Add(Tuple.Create(upd, exe));
				}
			};

			foreach (var running in runningPaths)
			{
				var parent = Path.GetDirectoryName(running);
				if (parent != null && Path.GetFileName(parent).StartsWith("app-", StringComparison.OrdinalIgnoreCase))
				{
					addDirect(running);
					var root = Path.GetDirectoryName(parent);
					if (root != null)
					{
						addUpdate(Path.Combine(root, "Update.exe"), Path.GetFileName(running));
					}
				}
				else
				{
					addDirect(running);
				}
			}

			var localAppData = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
			var channels = new List<Tuple<string, string>>
			{
				Tuple.Create(Path.Combine(localAppData, "Discord"), "Discord.exe"),
				Tuple.Create(Path.Combine(localAppData, "DiscordPTB"), "DiscordPTB.exe"),
				Tuple.Create(Path.Combine(localAppData, "DiscordCanary"), "DiscordCanary.exe")
			};

			var extraDirs = new List<string>();
			extraDirs.AddRange(FindDiscordDirsFromRegistry());
			foreach (var baseDir in new[]
			{
				localAppData,
				Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
				Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86)
			})
			{
				if (string.IsNullOrEmpty(baseDir) || !Directory.Exists(baseDir)) continue;
				try
				{
					extraDirs.AddRange(Directory.GetDirectories(baseDir, "Discord*"));
				}
				catch { }
			}

			foreach (var dir in extraDirs)
			{
				var lower = Path.GetFileName(dir).ToLowerInvariant();
				var exe = lower.Contains("ptb") ? "DiscordPTB.exe"
					: lower.Contains("canary") ? "DiscordCanary.exe"
					: "Discord.exe";
				if (!channels.Any(c => string.Equals(c.Item1, dir, StringComparison.OrdinalIgnoreCase)))
				{
					channels.Add(Tuple.Create(dir, exe));
				}
			}

			foreach (var target in FindShortcutTargets())
			{
				var fileName = Path.GetFileName(target);
				if (string.Equals(fileName, "Update.exe", StringComparison.OrdinalIgnoreCase))
				{
					var dir = Path.GetDirectoryName(target);
					if (dir != null)
					{
						var lower = Path.GetFileName(dir).ToLowerInvariant();
						var exe = lower.Contains("ptb") ? "DiscordPTB.exe"
							: lower.Contains("canary") ? "DiscordCanary.exe"
							: "Discord.exe";
						addUpdate(target, exe);
						if (!channels.Any(c => string.Equals(c.Item1, dir, StringComparison.OrdinalIgnoreCase)))
						{
							channels.Add(Tuple.Create(dir, exe));
						}
					}
				}
				else if (fileName != null && fileName.StartsWith("Discord", StringComparison.OrdinalIgnoreCase))
				{
					addDirect(target);
				}
			}

			foreach (var ch in channels)
			{
				if (!Directory.Exists(ch.Item1)) continue;
				var nextVer = ReadNextVersionFromInstallState(ch.Item1);
				if (!string.IsNullOrEmpty(nextVer))
				{
					addDirect(Path.Combine(ch.Item1, "app-" + nextVer, ch.Item2));
				}

				try
				{
					var appDirs = Directory.GetDirectories(ch.Item1, "app-*")
						.Select(Path.GetFileName)
						.ToList();
					appDirs.Sort(CompareVersionDesc);
					foreach (var dir in appDirs)
					{
						addDirect(Path.Combine(ch.Item1, dir, ch.Item2));
					}
				}
				catch { }

				addDirect(Path.Combine(ch.Item1, ch.Item2));
				addUpdate(Path.Combine(ch.Item1, "Update.exe"), ch.Item2);
			}
			directExes = localDirect;
			updateLaunchers = localUpdates;
		}

		private static string DetectChannelName(string pathOrUrl)
		{
			var s = (pathOrUrl ?? "").ToLowerInvariant();
			if (s.Contains("ptb")) return "Discord PTB";
			if (s.Contains("canary")) return "Discord Canary";
			return "Discord Stable";
		}

		private static async Task<Tuple<string, DebugTarget, int>> WaitForDiscordTargetAsync(
			int port, int portTimeoutMs, int totalTimeoutMs, Action<string, string> onLog)
		{
			var sw = Stopwatch.StartNew();
			bool portOpened = false;
			long lastLog = 0;

			while (sw.ElapsedMilliseconds < totalTimeoutMs)
			{
				await Task.Delay(1200).ConfigureAwait(false);
				int probePort = port;

				bool failedProbe = false;
				try
				{
					var targets = await GetDebugTargetsAsync(probePort).ConfigureAwait(false);
					portOpened = true;
					var page = SelectBestDiscordPage(targets);
					if (page != null)
					{
						await Task.Delay(2000).ConfigureAwait(false);
						return Tuple.Create("READY", page, probePort);
					}
					if (sw.ElapsedMilliseconds - lastLog >= 12000)
					{
						if (onLog != null) onLog("BOOT", "Discord is updating or loading, please wait...");
						lastLog = sw.ElapsedMilliseconds;
					}
				}
				catch
				{
					failedProbe = true;
				}

				if (failedProbe)
				{
					bool updaterRunning = IsProcessAlive("Update") || IsProcessAlive("updater_bootstrap");
					List<string> rPaths;
					int? actualPort;
					DetectRunningDiscordInfo(out rPaths, out actualPort);

					if (actualPort.HasValue && actualPort.Value != probePort)
					{
						DebugTarget altPage = null;
						try
						{
							var altTargets = await GetDebugTargetsAsync(actualPort.Value).ConfigureAwait(false);
							altPage = SelectBestDiscordPage(altTargets);
						}
						catch { }
						if (altPage != null)
						{
							await Task.Delay(2000).ConfigureAwait(false);
							return Tuple.Create("READY", altPage, actualPort.Value);
						}
					}

					// If updater restarted Discord without --remote-debugging-port, trigger clean relaunch quickly
					if (!updaterRunning && !portOpened && sw.ElapsedMilliseconds >= 12000 && rPaths.Count > 0 && !actualPort.HasValue)
					{
						return Tuple.Create<string, DebugTarget, int>("RELAUNCH_NEEDED", null, probePort);
					}

					if (updaterRunning && sw.ElapsedMilliseconds - lastLog >= 10000)
					{
						if (onLog != null) onLog("BOOT", "Discord is installing an update, waiting...");
						lastLog = sw.ElapsedMilliseconds;
					}

					if (!portOpened && !updaterRunning && sw.ElapsedMilliseconds >= portTimeoutMs)
					{
						return Tuple.Create<string, DebugTarget, int>("PORT_TIMEOUT", null, probePort);
					}
				}
			}

			return Tuple.Create<string, DebugTarget, int>(portOpened ? "LOAD_TIMEOUT" : "PORT_TIMEOUT", null, port);
		}

		private static async Task<DiscordSessionInfo> TryAttachExistingAsync(int? runningPort, Action<string, string> onLog)
		{
			var ports = new List<int>();
			if (runningPort.HasValue) ports.Add(runningPort.Value);
			if (!ports.Contains(PreferredDebugPort)) ports.Add(PreferredDebugPort);

			foreach (var port in ports)
			{
				try
				{
					var targets = await GetDebugTargetsAsync(port).ConfigureAwait(false);
					var page = SelectBestDiscordPage(targets);
					if (page != null)
					{
						if (onLog != null)
						{
							onLog("BOOT", "Attached to existing Discord session on port " + port + " (no restart needed).");
						}
						return new DiscordSessionInfo
						{
							Port = port,
							Page = page,
							Channel = DetectChannelName(page.Url)
						};
					}
				}
				catch { }
			}
			return null;
		}

		public static async Task<DiscordSessionInfo> EnsureDiscordDebugReadyAsync(Action<string, string> onLog)
		{
			List<string> runningPaths;
			int? runningPort;
			DetectRunningDiscordInfo(out runningPaths, out runningPort);

			var attached = await TryAttachExistingAsync(runningPort, onLog).ConfigureAwait(false);
			if (attached != null) return attached;

			List<string> directExes;
			List<Tuple<string, string>> updateLaunchers;
			FindDiscordInstallations(runningPaths, out directExes, out updateLaunchers);

			if (directExes.Count == 0 && updateLaunchers.Count == 0)
			{
				throw new Exception("Discord Desktop was not found. Please install Discord (Standard, PTB, or Canary) and sign in.");
			}

			if (GetAliveDiscordImages().Count > 0 && onLog != null)
			{
				onLog("BOOT", "Restarting Discord cleanly (preserving your login session)...");
			}
			await KillAllDiscordProcessesAsync(onLog).ConfigureAwait(false);

			bool relaunchRequested = false;
			for (int pass = 0; pass < 2; pass++)
			{
				if (pass == 1)
				{
					if (!relaunchRequested) break;
					relaunchRequested = false;
					DetectRunningDiscordInfo(out runningPaths, out runningPort);
					FindDiscordInstallations(runningPaths, out directExes, out updateLaunchers);
					await KillAllDiscordProcessesAsync(onLog).ConfigureAwait(false);
				}

				foreach (var exe in directExes)
				{
					int port = ChooseFreeDebugPort(onLog);
					string channel = DetectChannelName(exe);
					if (onLog != null) onLog("BOOT", "Launching " + channel + " on debug port " + port + "...");

					try
					{
						Process.Start(new ProcessStartInfo
						{
							FileName = exe,
							WorkingDirectory = Path.GetDirectoryName(exe),
							Arguments = "--remote-debugging-port=" + port + " --remote-allow-origins=* --disable-backgrounding-occluded-windows --disable-renderer-backgrounding",
							UseShellExecute = false
						});
					}
					catch
					{
						continue;
					}

					var res = await WaitForDiscordTargetAsync(port, 35000, 120000, onLog).ConfigureAwait(false);
					if (res.Item1 == "READY")
					{
						return new DiscordSessionInfo { Port = res.Item3, Page = res.Item2, Channel = channel };
					}
					if (res.Item1 == "LOAD_TIMEOUT")
					{
						throw new Exception("Discord opened port " + port + " but did not finish loading within 2 minutes.");
					}
					if (res.Item1 == "RELAUNCH_NEEDED" && pass == 0)
					{
						if (onLog != null) onLog("BOOT", "Discord finished updating and restarted; re-attaching debug bridge...");
						relaunchRequested = true;
						break;
					}
					await KillAllDiscordProcessesAsync(onLog).ConfigureAwait(false);
				}
			}

			foreach (var launcher in updateLaunchers)
			{
				int port = ChooseFreeDebugPort(onLog);
				string channel = DetectChannelName(launcher.Item2);
				if (onLog != null) onLog("BOOT", "Launching " + channel + " via Update.exe on port " + port + "...");

				try
				{
					Process.Start(new ProcessStartInfo
					{
						FileName = launcher.Item1,
						WorkingDirectory = Path.GetDirectoryName(launcher.Item1),
						Arguments = "--processStart " + launcher.Item2 + " --process-start-args=\"--remote-debugging-port=" + port + " --remote-allow-origins=* --disable-backgrounding-occluded-windows --disable-renderer-backgrounding\"",
						UseShellExecute = false
					});
				}
				catch
				{
					continue;
				}

				var res = await WaitForDiscordTargetAsync(port, 40000, 120000, onLog).ConfigureAwait(false);
				if (res.Item1 == "READY")
				{
					return new DiscordSessionInfo { Port = res.Item3, Page = res.Item2, Channel = channel };
				}
				if (res.Item1 == "LOAD_TIMEOUT")
				{
					throw new Exception("Discord opened port " + port + " but did not finish loading within 2 minutes.");
				}
				await KillAllDiscordProcessesAsync(onLog).ConfigureAwait(false);
			}

			throw new Exception("Timed out waiting for Discord to open a remote debugging port.");
		}
	}
}
