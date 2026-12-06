const http = require("http");
const { spawn, execSync } = require("child_process");
const path = require("path");
const fs = require("fs");
const WebSocket = require("ws");

const DEBUG_PORT = 9222;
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

function getDebugTargets() {
	return new Promise((resolve, reject) => {
		const req = http.get(`http://127.0.0.1:${DEBUG_PORT}/json`, (res) => {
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
		req.setTimeout(1500, () => {
			req.destroy();
			reject(new Error("timeout"));
		});
	});
}

function findDirectDiscordExe() {
	const discordDir = path.join(process.env.LOCALAPPDATA || "", "Discord");
	if (!fs.existsSync(discordDir)) return null;
	const appDirs = fs.readdirSync(discordDir)
		.filter(name => name.startsWith("app-"))
		.sort()
		.reverse();
	for (const dir of appDirs) {
		const candidate = path.join(discordDir, dir, "Discord.exe");
		if (fs.existsSync(candidate)) return candidate;
	}
	return null;
}

async function waitForDiscordTarget(attempts, delayMs) {
	for (let i = 0; i < attempts; i++) {
		await new Promise(r => setTimeout(r, delayMs));
		try {
			const targets = await getDebugTargets();
			if (targets.some(t => t.type === "page" && t.url.includes("discord.com"))) {
				await new Promise(r => setTimeout(r, 4000));
				return true;
			}
		} catch (_) {}
	}
	return false;
}

async function ensureDiscordDebugReady() {
	try {
		const targets = await getDebugTargets();
		if (targets.some(t => t.type === "page" && t.url.includes("discord.com"))) {
			console.log("[BOOT] Attached to running Discord debug session on port 9222.");
			return;
		}
	} catch (_) {}

	console.log("[BOOT] Restarting Discord with remote debugging port 9222...");
	try {
		execSync("taskkill /F /IM Discord.exe", { stdio: "ignore" });
	} catch (_) {}

	await new Promise(r => setTimeout(r, 2000));

	const updateExe = path.join(process.env.LOCALAPPDATA || "", "Discord", "Update.exe");
	if (!fs.existsSync(updateExe)) {
		throw new Error(`Discord Update.exe not found at: ${updateExe}`);
	}

	spawn(
		updateExe,
		["--processStart", "Discord.exe", `--process-start-args=--remote-debugging-port=${DEBUG_PORT}`],
		{ detached: true, stdio: "ignore" }
	).unref();

	console.log("[BOOT] Waiting for Discord client to load...");
	if (await waitForDiscordTarget(12, 1500)) {
		return;
	}

	const directExe = findDirectDiscordExe();
	if (directExe) {
		console.log("[BOOT] Retrying direct Discord launch with debug flag...");
		try {
			execSync("taskkill /F /IM Discord.exe", { stdio: "ignore" });
		} catch (_) {}
		await new Promise(r => setTimeout(r, 1500));
		spawn(directExe, [`--remote-debugging-port=${DEBUG_PORT}`], {
			detached: true,
			stdio: "ignore"
		}).unref();

		if (await waitForDiscordTarget(20, 1500)) {
			return;
		}
	}

	throw new Error("Timed out waiting for Discord to open on port 9222.");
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

	const targets = await getDebugTargets();
	const discordPage = targets.find(t => t.type === "page" && t.url.includes("discord.com"));
	if (!discordPage || !discordPage.webSocketDebuggerUrl) {
		throw new Error("Discord page target not found.");
	}

	activeWs = new WebSocket(discordPage.webSocketDebuggerUrl);

	activeWs.on("open", () => {
		activeWs.send(JSON.stringify({ id: 1, method: "Runtime.enable" }));
		activeWs.send(JSON.stringify({
			id: 2,
			method: "Runtime.evaluate",
			params: { expression: START_PAYLOAD, returnByValue: true }
		}));
	});

	activeWs.on("message", (raw) => {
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
				console.log("[WAIT] Discord still loading modules, retrying in 3s...");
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

main().catch(err => {
	console.error("[FATAL]", err.message);
	setTimeout(() => process.exit(1), 4000);
});
