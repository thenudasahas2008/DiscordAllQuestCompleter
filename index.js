const http = require("http");
const net = require("net");
const { spawn, execSync } = require("child_process");
const path = require("path");
const fs = require("fs");
const WebSocket = require("ws");

const PREFERRED_DEBUG_PORT = 9222;
const DISCORD_IMAGE_NAMES = [
	"Discord.exe",
	"DiscordPTB.exe",
	"DiscordCanary.exe",
	"Update.exe",
	"updater_bootstrap.exe"
];

let activeDebugPort = PREFERRED_DEBUG_PORT;
let activeWs = null;
let isShuttingDown = false;
let resolveStopAck = null;

const START_PAYLOAD = `
(() => {
	if (window.__QUEST_RUNNER_ACTIVE__) {
		return "ALREADY_RUNNING";
	}
	window.__QUEST_RUNNER_ACTIVE__ = true;
	window.__QUEST_STOP_FLAG__ = false;
	window.__QUEST_CLEANUPS__ = [];

	delete window.$;
	if (typeof webpackChunkdiscord_app === "undefined") {
		window.__QUEST_RUNNER_ACTIVE__ = false;
		return "NOT_READY";
	}

	let wpRequire = webpackChunkdiscord_app.push([[Symbol()], {}, r => r]);
	webpackChunkdiscord_app.pop();

	const modules = Object.values(wpRequire.c);
	let ApplicationStreamingStore = modules.find(x => x?.exports?.A?.__proto__?.getStreamerActiveStreamMetadata)?.exports.A;
	let RunningGameStore = modules.find(x => x?.exports?.Ay?.getRunningGames)?.exports.Ay;
	let QuestsStore = modules.find(x => x?.exports?.A?.__proto__?.getQuest)?.exports.A;
	let ChannelStore = modules.find(x => x?.exports?.A?.__proto__?.getAllThreadsForParent)?.exports.A;
	let GuildChannelStore = modules.find(x => x?.exports?.A?.__proto__?.getSFWDefaultChannel)?.exports.A;
	let FluxDispatcher = modules.find(x => x?.exports?.h?.__proto__?.flushWaitQueue)?.exports.h;
	let api = modules.find(x => x?.exports?.Bo?.get)?.exports.Bo;

	if (!QuestsStore || !api || !FluxDispatcher) {
		window.__QUEST_RUNNER_ACTIVE__ = false;
		return "NOT_READY";
	}

	const supportedTasks = [
		"WATCH_VIDEO",
		"PLAY_ON_DESKTOP",
		"STREAM_ON_DESKTOP",
		"PLAY_ACTIVITY",
		"WATCH_VIDEO_ON_MOBILE"
	];

	const sleep = (ms) => new Promise(resolve => {
		let done = false;
		const finish = () => {
			if (!done) {
				done = true;
				resolve();
			}
		};
		const t = setTimeout(finish, ms);
		window.__QUEST_CLEANUPS__.push(() => {
			clearTimeout(t);
			finish();
		});
	});

	async function runQueue() {
		try {
			let quests = [...QuestsStore.quests.values()].filter(x =>
				!x.userStatus?.completedAt &&
				new Date(x.config.expiresAt).getTime() > Date.now() &&
				supportedTasks.find(y => Object.keys((x.config.taskConfig ?? x.config.taskConfigV2)?.tasks ?? {}).includes(y))
			);

			if (quests.length === 0) {
				console.log("[IDLE] No active uncompleted quests found.");
				window.__QUEST_RUNNER_ACTIVE__ = false;
				return;
			}

			console.log(\`[QUEUE] Found \${quests.length} quest(s) to process.\`);
			let isApp = typeof DiscordNative !== "undefined";

			while (quests.length > 0 && !window.__QUEST_STOP_FLAG__) {
				const quest = quests.pop();
				if (!quest) break;

				const questName = quest.config.messages.questName;

				if (!quest.userStatus?.enrolledAt) {
					console.log(\`[ENROLL] Accepting quest: \${questName}\`);
					try {
						await api.post({
							url: \`/quests/\${quest.id}/enroll\`,
							body: { location: 11, is_targeted: false, metadata_raw: null }
						});
						await sleep(1500);
						if (window.__QUEST_STOP_FLAG__) break;
					} catch (err) {
						console.log(\`[ERROR] Enroll failed for \${questName}: \${err?.message ?? err}\`);
						continue;
					}
				}

				const pid = Math.floor(Math.random() * 30000) + 1000;
				const taskConfig = quest.config.taskConfig ?? quest.config.taskConfigV2;
				const taskName = supportedTasks.find(x => taskConfig.tasks[x] != null);
				const taskData = taskConfig.tasks[taskName];
				const applicationId = quest.config.application?.id ?? taskData.applications?.[0]?.id;
				const secondsNeeded = taskData.target;
				let secondsDone = quest.userStatus?.progress?.[taskName]?.value ?? 0;

				if (taskName === "WATCH_VIDEO" || taskName === "WATCH_VIDEO_ON_MOBILE") {
					const maxFuture = 10;
					const speed = 7;
					const enrolledAt = new Date(quest.userStatus?.enrolledAt ?? Date.now()).getTime();
					let completed = false;

					console.log(\`[WATCH] Auto-advancing watch timer for: \${questName} (\${secondsNeeded}s)\`);

					while (!window.__QUEST_STOP_FLAG__) {
						const maxAllowed = Math.floor((Date.now() - enrolledAt) / 1000) + maxFuture;
						const diff = maxAllowed - secondsDone;
						const timestamp = secondsDone + speed;

						if (diff >= speed) {
							try {
								const res = await api.post({
									url: \`/quests/\${quest.id}/video-progress\`,
									body: { timestamp: Math.min(secondsNeeded, timestamp + Math.random()) }
								});
								completed = res.body?.completed_at != null;
								secondsDone = Math.min(secondsNeeded, timestamp);
								console.log(\`[WATCH] \${questName}: \${secondsDone}s / \${secondsNeeded}s\`);
							} catch (e) {
								console.log(\`[ERROR] Progress tick failed for \${questName}: \${e?.message ?? e}\`);
								break;
							}
						}

						if (timestamp >= secondsNeeded) break;
						await sleep(1000);
					}

					if (!window.__QUEST_STOP_FLAG__ && !completed) {
						try {
							await api.post({
								url: \`/quests/\${quest.id}/video-progress\`,
								body: { timestamp: secondsNeeded }
							});
						} catch (e) {
							console.log(\`[ERROR] Final watch tick failed for \${questName}: \${e?.message ?? e}\`);
						}
					}

					if (!window.__QUEST_STOP_FLAG__) {
						console.log(\`[DONE] Completed: \${questName}\`);
					}

				} else if (taskName === "PLAY_ON_DESKTOP" && isApp && RunningGameStore) {
					try {
						const res = await api.get({ url: \`/applications/public?application_ids=\${applicationId}\` });
						const appData = res.body?.[0];
						if (!appData) {
							console.log(\`[ERROR] Application metadata missing for \${questName}\`);
							continue;
						}
						const exeName = appData.executables?.find(x => x.os === "win32")?.name?.replace(">", "") ?? appData.name.replace(/[\\/\\\\:*?"<>|]/g, "");

						await new Promise((resolve) => {
							if (window.__QUEST_STOP_FLAG__) {
								resolve();
								return;
							}

							const fakeGame = {
								cmdLine: \`C:\\\\Program Files\\\\\${appData.name}\\\\\${exeName}\`,
								exeName,
								exePath: \`c:/program files/\${appData.name.toLowerCase()}/\${exeName}\`,
								hidden: false,
								isLauncher: false,
								id: applicationId,
								name: appData.name,
								pid,
								pidPath: [pid],
								processName: appData.name,
								start: Date.now(),
							};

							const realGames = RunningGameStore.getRunningGames();
							const fakeGames = [fakeGame];
							const realGetRunningGames = RunningGameStore.getRunningGames;
							const realGetGameForPID = RunningGameStore.getGameForPID;
							let cleaned = false;

							RunningGameStore.getRunningGames = () => fakeGames;
							RunningGameStore.getGameForPID = (p) => fakeGames.find(x => x.pid === p);
							FluxDispatcher.dispatch({ type: "RUNNING_GAMES_CHANGE", removed: realGames, added: [fakeGame], games: fakeGames });

							const cleanupGame = () => {
								if (cleaned) return;
								cleaned = true;
								RunningGameStore.getRunningGames = realGetRunningGames;
								RunningGameStore.getGameForPID = realGetGameForPID;
								FluxDispatcher.dispatch({ type: "RUNNING_GAMES_CHANGE", removed: [fakeGame], added: [], games: [] });
								FluxDispatcher.unsubscribe("QUESTS_SEND_HEARTBEAT_SUCCESS", onHeartbeat);
								resolve();
							};

							const onHeartbeat = (data) => {
								if (window.__QUEST_STOP_FLAG__) {
									cleanupGame();
									return;
								}
								if (data.questId && data.questId !== quest.id) return;
								let progress = quest.config.configVersion === 1
									? data.userStatus.streamProgressSeconds
									: Math.floor(data.userStatus.progress?.PLAY_ON_DESKTOP?.value ?? 0);
								console.log(\`[GAME] \${questName}: \${progress}s / \${secondsNeeded}s\`);
								if (progress >= secondsNeeded) {
									console.log(\`[DONE] Completed: \${questName}\`);
									cleanupGame();
								}
							};

							window.__QUEST_CLEANUPS__.push(cleanupGame);
							FluxDispatcher.subscribe("QUESTS_SEND_HEARTBEAT_SUCCESS", onHeartbeat);
							console.log(\`[GAME] Spoofing \${appData.name} for \${questName}...\`);
						});
					} catch (e) {
						console.log(\`[ERROR] PLAY_ON_DESKTOP failed for \${questName}: \${e?.message ?? e}\`);
					}

				} else if (taskName === "STREAM_ON_DESKTOP" && isApp && ApplicationStreamingStore) {
					await new Promise((resolve) => {
						if (window.__QUEST_STOP_FLAG__) {
							resolve();
							return;
						}

						let realFunc = ApplicationStreamingStore.getStreamerActiveStreamMetadata;
						let cleaned = false;
						ApplicationStreamingStore.getStreamerActiveStreamMetadata = () => ({ id: applicationId, pid, sourceName: null });

						const cleanupStream = () => {
							if (cleaned) return;
							cleaned = true;
							ApplicationStreamingStore.getStreamerActiveStreamMetadata = realFunc;
							FluxDispatcher.unsubscribe("QUESTS_SEND_HEARTBEAT_SUCCESS", onHeartbeat);
							resolve();
						};

						const onHeartbeat = (data) => {
							if (window.__QUEST_STOP_FLAG__) {
								cleanupStream();
								return;
							}
							if (data.questId && data.questId !== quest.id) return;
							let progress = quest.config.configVersion === 1
								? data.userStatus.streamProgressSeconds
								: Math.floor(data.userStatus.progress?.STREAM_ON_DESKTOP?.value ?? 0);
							console.log(\`[STREAM] \${questName}: \${progress}s / \${secondsNeeded}s\`);
							if (progress >= secondsNeeded) {
								console.log(\`[DONE] Completed: \${questName}\`);
								cleanupStream();
							}
						};

						window.__QUEST_CLEANUPS__.push(cleanupStream);
						FluxDispatcher.subscribe("QUESTS_SEND_HEARTBEAT_SUCCESS", onHeartbeat);
						console.log(\`[STREAM] Spoofing stream for \${questName} (stream any window in VC with 1+ person)...\`);
					});

				} else if (taskName === "PLAY_ACTIVITY" && ChannelStore && GuildChannelStore) {
					const privateChannelId = ChannelStore.getSortedPrivateChannels()[0]?.id;
					const guildWithVoice = Object.values(GuildChannelStore.getAllGuilds()).find(x => x != null && x.VOCAL?.length > 0);
					const channelId = privateChannelId ?? guildWithVoice?.VOCAL?.[0]?.channel?.id;

					if (!channelId) {
						console.log(\`[ERROR] No private or voice channel found for \${questName}\`);
						continue;
					}

					const streamKey = \`call:\${channelId}:1\`;

					while (!window.__QUEST_STOP_FLAG__) {
						try {
							const res = await api.post({
								url: \`/quests/\${quest.id}/heartbeat\`,
								body: { stream_key: streamKey, terminal: false }
							});
							const progress = res.body?.progress?.PLAY_ACTIVITY?.value ?? 0;
							console.log(\`[ACTIVITY] \${questName}: \${progress}s / \${secondsNeeded}s\`);
							if (progress >= secondsNeeded) {
								await api.post({
									url: \`/quests/\${quest.id}/heartbeat\`,
									body: { stream_key: streamKey, terminal: true }
								});
								console.log(\`[DONE] Completed: \${questName}\`);
								break;
							}
						} catch (e) {
							console.log(\`[ERROR] Activity heartbeat failed for \${questName}: \${e?.message ?? e}\`);
							break;
						}
						await sleep(20000);
					}
				} else {
					console.log(\`[SKIP] Unsupported or unavailable desktop module for: \${questName} (\${taskName})\`);
				}
			}

			window.__QUEST_RUNNER_ACTIVE__ = false;
			if (window.__QUEST_STOP_FLAG__) {
				console.log("[STOPPED] Quest runner halted by user.");
			} else {
				console.log("[ALL_DONE] All queued quests finished. Claim your rewards in Discord!");
			}
		} catch (fatalErr) {
			window.__QUEST_RUNNER_ACTIVE__ = false;
			console.log(\`[ERROR] Quest runner failed: \${fatalErr?.message ?? fatalErr}\`);
		}
	}

	runQueue();
	return "STARTED";
})();
`;

const STOP_PAYLOAD = `
(() => {
	window.__QUEST_STOP_FLAG__ = true;
	if (Array.isArray(window.__QUEST_CLEANUPS__)) {
		for (const fn of window.__QUEST_CLEANUPS__) {
			try { fn(); } catch (_) {}
		}
		window.__QUEST_CLEANUPS__ = [];
	}
	window.__QUEST_RUNNER_ACTIVE__ = false;
	return "STOPPED";
})();
`;

function sleepMs(ms) {
	return new Promise(r => setTimeout(r, ms));
}

function isDiscordPageTarget(target) {
	return Boolean(
		target &&
		target.type === "page" &&
		typeof target.url === "string" &&
		(target.url.includes("discord.com") || target.url.includes("discordapp.com"))
	);
}

function getDebugTargets(port = activeDebugPort) {
	return new Promise((resolve, reject) => {
		const req = http.get(`http://127.0.0.1:${port}/json`, (res) => {
			let data = "";
			res.on("data", chunk => data += chunk);
			res.on("end", () => {
				try {
					resolve(JSON.parse(data));
				} catch (e) {
					reject(e);
				}
			});
		});
		req.on("error", reject);
		req.setTimeout(2000, () => {
			req.destroy();
			reject(new Error("timeout"));
		});
	});
}

function checkPortFree(port) {
	return new Promise((resolve) => {
		const srv = net.createServer();
		srv.unref();
		srv.once("error", () => resolve(null));
		srv.listen(port, "127.0.0.1", () => {
			const addr = srv.address();
			const boundPort = addr && typeof addr === "object" ? addr.port : null;
			srv.close(() => resolve(boundPort));
		});
	});
}

async function chooseFreeDebugPort() {
	if (await checkPortFree(PREFERRED_DEBUG_PORT)) {
		return PREFERRED_DEBUG_PORT;
	}
	const ephemeral = await checkPortFree(0);
	if (!ephemeral) {
		throw new Error("Could not find a free local TCP port for remote debugging.");
	}
	console.log(`[BOOT] Port ${PREFERRED_DEBUG_PORT} is busy; using free port ${ephemeral} instead.`);
	return ephemeral;
}

function getAliveDiscordImages() {
	try {
		const out = execSync("tasklist /FO CSV /NH", { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
		const lowerOut = out.toLowerCase();
		return DISCORD_IMAGE_NAMES.filter(img => lowerOut.includes(`"${img.toLowerCase()}"`));
	} catch (_) {
		return [];
	}
}

function detectRunningDiscordInfo() {
	const info = { paths: [], debugPort: null };
	try {
		const psScript = [
			"Get-CimInstance Win32_Process -Filter \"Name='Discord.exe' OR Name='DiscordPTB.exe' OR Name='DiscordCanary.exe'\"",
			"| Select-Object ExecutablePath, CommandLine",
			"| ConvertTo-Json -Compress"
		].join(" ");
		const out = execSync(`powershell -NoProfile -Command "${psScript.replace(/"/g, '\\"')}"`, {
			encoding: "utf8",
			timeout: 5000,
			stdio: ["ignore", "pipe", "ignore"]
		}).trim();
		if (!out) return info;

		const parsed = JSON.parse(out);
		const list = Array.isArray(parsed) ? parsed : [parsed];
		for (const proc of list) {
			if (proc?.ExecutablePath && fs.existsSync(proc.ExecutablePath)) {
				if (!info.paths.includes(proc.ExecutablePath)) {
					info.paths.push(proc.ExecutablePath);
				}
			}
			const cmd = proc?.CommandLine || "";
			const match = cmd.match(/--remote-debugging-port=(\d+)/i);
			if (match && !info.debugPort) {
				info.debugPort = Number(match[1]);
			}
		}
	} catch (_) {}
	return info;
}

async function killAllDiscordProcesses() {
	let alive = getAliveDiscordImages();
	if (alive.length === 0) return;

	const killArgs = alive.map(img => `/IM "${img}"`).join(" ");
	try {
		execSync(`taskkill /F /T ${killArgs}`, { stdio: "ignore" });
	} catch (_) {}

	for (let i = 0; i < 8; i++) {
		await sleepMs(450);
		alive = getAliveDiscordImages();
		if (alive.length === 0) {
			await sleepMs(1200);
			return;
		}
	}

	// If Discord is running elevated (Administrator), normal taskkill gets Access Denied.
	// Trigger a one-time UAC prompt solely to terminate the elevated Discord process.
	console.log("[BOOT] Discord is running with Administrator privileges.");
	console.log("[BOOT] Requesting one-time UAC permission to close elevated Discord...");
	const elevatedKillCmd = alive.map(img => `/IM ${img}`).join(" ");
	try {
		execSync(
			`powershell -NoProfile -Command "Start-Process cmd -ArgumentList '/c taskkill /F /T ${elevatedKillCmd}' -Verb RunAs -WindowStyle Hidden -Wait"`,
			{ stdio: "ignore", timeout: 30000 }
		);
	} catch (_) {}

	for (let i = 0; i < 10; i++) {
		await sleepMs(500);
		alive = getAliveDiscordImages();
		if (alive.length === 0) {
			await sleepMs(1200);
			return;
		}
	}

	throw new Error(
		`Could not close running Discord (${alive.join(", ")}). Please quit Discord from the system tray or approve the UAC prompt, then try again.`
	);
}

function readNextVersionFromInstallState(channelDir) {
	try {
		const tomlPath = path.join(channelDir, "install-state", "app.toml");
		if (!fs.existsSync(tomlPath)) return null;
		const content = fs.readFileSync(tomlPath, "utf8");
		const match = content.match(/next\s*=\s*"([^"]+)"/);
		return match ? match[1] : null;
	} catch (_) {
		return null;
	}
}

function findDiscordInstallations(runningPaths = []) {
	const directExes = [];
	const updateLaunchers = [];

	const addDirect = (exePath) => {
		if (exePath && fs.existsSync(exePath) && !directExes.includes(exePath)) {
			directExes.push(exePath);
		}
	};

	const addUpdate = (updateExe, exeName) => {
		if (
			updateExe &&
			fs.existsSync(updateExe) &&
			!updateLaunchers.some(u => u.updateExe === updateExe && u.exeName === exeName)
		) {
			updateLaunchers.push({ updateExe, exeName });
		}
	};

	for (const runningExe of runningPaths) {
		const dirName = path.basename(path.dirname(runningExe));
		if (dirName.startsWith("app-")) {
			addDirect(runningExe);
			const parentDir = path.dirname(path.dirname(runningExe));
			addUpdate(path.join(parentDir, "Update.exe"), path.basename(runningExe));
		}
	}

	const localAppData = process.env.LOCALAPPDATA || "";
	const channels = [
		{ folder: "Discord", exe: "Discord.exe" },
		{ folder: "DiscordPTB", exe: "DiscordPTB.exe" },
		{ folder: "DiscordCanary", exe: "DiscordCanary.exe" }
	];

	for (const ch of channels) {
		const channelDir = path.join(localAppData, ch.folder);
		if (!fs.existsSync(channelDir)) continue;

		const nextVer = readNextVersionFromInstallState(channelDir);
		if (nextVer) {
			addDirect(path.join(channelDir, `app-${nextVer}`, ch.exe));
		}

		try {
			const appDirs = fs.readdirSync(channelDir)
				.filter(name => name.startsWith("app-"))
				.sort((a, b) => b.localeCompare(a, undefined, { numeric: true, sensitivity: "base" }));
			for (const dir of appDirs) {
				addDirect(path.join(channelDir, dir, ch.exe));
			}
		} catch (_) {}

		addUpdate(path.join(channelDir, "Update.exe"), ch.exe);
	}

	return { directExes, updateLaunchers };
}

async function waitForDiscordTarget(port, { portTimeoutMs, totalTimeoutMs }) {
	const start = Date.now();
	let portOpened = false;
	let lastLoadingLog = 0;

	while (Date.now() - start < totalTimeoutMs) {
		await sleepMs(1500);
		try {
			const targets = await getDebugTargets(port);
			if (!portOpened) {
				portOpened = true;
			}
			if (targets.some(isDiscordPageTarget)) {
				await sleepMs(3000);
				return "READY";
			}
			const now = Date.now();
			if (now - lastLoadingLog >= 12000) {
				console.log("[BOOT] Discord is updating or loading, please wait...");
				lastLoadingLog = now;
			}
		} catch (_) {
			if (!portOpened && Date.now() - start >= portTimeoutMs) {
				return "PORT_TIMEOUT";
			}
		}
	}

	return portOpened ? "LOAD_TIMEOUT" : "PORT_TIMEOUT";
}

async function tryAttachExistingDebugSession(candidatePorts) {
	for (const port of candidatePorts) {
		if (!port) continue;
		try {
			const targets = await getDebugTargets(port);
			if (targets.some(isDiscordPageTarget)) {
				activeDebugPort = port;
				console.log(`[BOOT] Attached to running Discord debug session on port ${port}.`);
				return true;
			}
		} catch (_) {}
	}
	return false;
}

async function ensureDiscordDebugReady() {
	const runningInfo = detectRunningDiscordInfo();

	if (await tryAttachExistingDebugSession([runningInfo.debugPort, PREFERRED_DEBUG_PORT])) {
		return;
	}

	const installs = findDiscordInstallations(runningInfo.paths);
	if (installs.directExes.length === 0 && installs.updateLaunchers.length === 0) {
		throw new Error(
			"Discord Desktop installation not found. Please install Discord (Standard, PTB, or Canary) and sign in."
		);
	}

	await killAllDiscordProcesses();

	// Strategy 1: Launch versioned Discord.exe directly (fastest, avoids Update.exe stripping flags)
	for (const directExe of installs.directExes) {
		activeDebugPort = await chooseFreeDebugPort();
		console.log(`[BOOT] Starting Discord with remote debugging on port ${activeDebugPort}...`);
		spawn(directExe, [`--remote-debugging-port=${activeDebugPort}`], {
			detached: true,
			stdio: "ignore"
		}).unref();

		console.log("[BOOT] Waiting for Discord client to load...");
		const status = await waitForDiscordTarget(activeDebugPort, {
			portTimeoutMs: 25000,
			totalTimeoutMs: 90000
		});
		if (status === "READY") {
			return;
		}
		if (status === "LOAD_TIMEOUT") {
			throw new Error(
				`Discord opened debug port ${activeDebugPort} but did not finish loading within 90s. Check your internet connection or Discord window.`
			);
		}
		await killAllDiscordProcesses();
	}

	// Strategy 2: Fallback to Update.exe launcher
	for (const launcher of installs.updateLaunchers) {
		activeDebugPort = await chooseFreeDebugPort();
		console.log(`[BOOT] Retrying via Discord updater on port ${activeDebugPort}...`);
		spawn(
			launcher.updateExe,
			["--processStart", launcher.exeName, `--process-start-args=--remote-debugging-port=${activeDebugPort}`],
			{ detached: true, stdio: "ignore" }
		).unref();

		const status = await waitForDiscordTarget(activeDebugPort, {
			portTimeoutMs: 30000,
			totalTimeoutMs: 90000
		});
		if (status === "READY") {
			return;
		}
		if (status === "LOAD_TIMEOUT") {
			throw new Error(
				`Discord opened debug port ${activeDebugPort} but did not finish loading within 90s. Check your internet connection or Discord window.`
			);
		}
		await killAllDiscordProcesses();
	}

	throw new Error(
		"Timed out waiting for Discord to open a remote debugging port. Make sure antivirus/firewall is not blocking Discord or this tool."
	);
}

async function stopAndExit() {
	if (isShuttingDown) return;
	isShuttingDown = true;
	console.log("\n[EXIT] Stopping all active quests and restoring Discord state...");

	if (activeWs && activeWs.readyState === WebSocket.OPEN) {
		try {
			const ackPromise = new Promise((resolve) => {
				resolveStopAck = resolve;
				setTimeout(resolve, 600);
			});
			activeWs.send(JSON.stringify({
				id: 999,
				method: "Runtime.evaluate",
				params: { expression: STOP_PAYLOAD, returnByValue: true }
			}));
			await ackPromise;
			activeWs.close();
		} catch (_) {}
	}

	console.log("[EXIT] Stopped cleanly. Goodbye.");
	process.exit(0);
}

process.on("SIGINT", stopAndExit);
process.on("SIGTERM", stopAndExit);
process.on("SIGHUP", stopAndExit);
process.on("SIGBREAK", stopAndExit);

async function main() {
	console.log("==================================================");
	console.log("  DISCORD QUEST AUTO-COMPLETER (WATCH + GAMES)");
	console.log("  Close this window or press Ctrl+C to STOP quests");
	console.log("==================================================\n");

	await ensureDiscordDebugReady();

	const targets = await getDebugTargets(activeDebugPort);
	const discordPage = targets.find(isDiscordPageTarget);
	if (!discordPage || !discordPage.webSocketDebuggerUrl) {
		throw new Error("Discord page target not found.");
	}

	let loginHintShown = false;
	activeWs = new WebSocket(discordPage.webSocketDebuggerUrl);

	activeWs.on("open", () => {
		activeWs.send(JSON.stringify({ id: 1, method: "Runtime.enable" }));
		activeWs.send(JSON.stringify({
			id: 2,
			method: "Runtime.evaluate",
			params: { expression: START_PAYLOAD, returnByValue: true }
		}));
	});

	activeWs.on("message", async (raw) => {
		let msg;
		try {
			msg = JSON.parse(raw.toString());
		} catch (_) {
			return;
		}

		if (msg.method === "Runtime.consoleAPICalled") {
			const text = msg.params.args.map(a => a.value ?? a.description).join(" ");
			if (text.startsWith("[")) {
				console.log(text);
			}
		} else if (msg.id === 2) {
			const status = msg.result?.result?.value;
			if (status === "NOT_READY") {
				let onLoginScreen = false;
				try {
					const currentTargets = await getDebugTargets(activeDebugPort);
					const page = currentTargets.find(isDiscordPageTarget);
					onLoginScreen = Boolean(page && page.url.includes("/login"));
				} catch (_) {}

				if (onLoginScreen) {
					if (!loginHintShown) {
						console.log("[WAIT] Please log in to your Discord account in the Discord window...");
						loginHintShown = true;
					}
				} else {
					console.log("[WAIT] Discord still loading modules, retrying in 3s...");
				}

				setTimeout(() => {
					if (!isShuttingDown && activeWs && activeWs.readyState === WebSocket.OPEN) {
						activeWs.send(JSON.stringify({
							id: 2,
							method: "Runtime.evaluate",
							params: { expression: START_PAYLOAD, returnByValue: true }
						}));
					}
				}, 3000);
			} else if (status === "ALREADY_RUNNING") {
				console.log("[BOOT] Quest runner is already active in Discord.");
			}
		} else if (msg.id === 999 && resolveStopAck) {
			resolveStopAck();
		}
	});

	activeWs.on("error", (err) => {
		if (!isShuttingDown) {
			console.error("[ERROR] WebSocket error:", err.message);
		}
	});

	activeWs.on("close", () => {
		if (!isShuttingDown) {
			console.log("[DISCONNECTED] Discord closed.");
			process.exit(0);
		}
	});
}

function waitBeforeFatalExit() {
	if (process.stdin.isTTY) {
		console.log("\nPress Enter or close this window to exit...");
		process.stdin.resume();
		process.stdin.once("data", () => process.exit(1));
		setTimeout(() => process.exit(1), 60000).unref();
	} else {
		setTimeout(() => process.exit(1), 15000);
	}
}

main().catch(err => {
	console.error("[FATAL]", err.message);
	waitBeforeFatalExit();
});
