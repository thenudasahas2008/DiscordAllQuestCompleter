(() => {
	const PREFIX = "__QSTUDIO__";
	const emit = (type, payload = {}) => {
		try {
			const serialized = JSON.stringify({ type, payload, ts: Date.now() });
			if (typeof window.__qstudioEmit === "function") {
				window.__qstudioEmit(serialized);
				return;
			}
			console.log(PREFIX + serialized);
		} catch (_) {}
	};

	if (window.__QSTUDIO__ && window.__QSTUDIO__.initialized) {
		return "ALREADY_INITIALIZED";
	}

	const SUPPORTED_TASKS = [
		"WATCH_VIDEO",
		"WATCH_VIDEO_ON_MOBILE",
		"PLAY_ON_DESKTOP",
		"STREAM_ON_DESKTOP",
		"PLAY_ACTIVITY"
	];

	const INTERACTIVE_TASKS = [
		"ACHIEVEMENT_IN_ACTIVITY"
	];

	const ACHIEVEMENT_TASKS = [
		"ACHIEVEMENT_IN_ACTIVITY",
		"ACHIEVEMENT_IN_GAME",
		"ACHIEVEMENT_IN_PLATFORM"
	];

	const CONSOLE_TASKS = [
		"PLAY_ON_XBOX",
		"PLAY_ON_PLAYSTATION"
	];

	const TASK_PRIORITY_LIST = [
		...SUPPORTED_TASKS,
		...INTERACTIVE_TASKS,
		...ACHIEVEMENT_TASKS,
		...CONSOLE_TASKS
	];

	function hasOwnFn(obj, name) {
		try {
			const d = Object.getOwnPropertyDescriptor(obj, name) || Object.getOwnPropertyDescriptor(Object.getPrototypeOf(obj) || {}, name);
			return !!(d && typeof d.value === "function");
		} catch (_) {
			return false;
		}
	}

	function safeProps(obj) {
		try {
			const own = Object.keys(obj);
			const proto = Object.getPrototypeOf(obj);
			const protoKeys = proto && proto !== Object.prototype ? Object.getOwnPropertyNames(proto) : [];
			return [...new Set([...own, ...protoKeys])];
		} catch (_) {
			return [];
		}
	}

	function findExport(modules, fastCheck, sigCheck, fluxNodes) {
		for (const mod of modules) {
			try {
				const fast = fastCheck(mod);
				if (fast) return { value: fast, mode: "fast" };
			} catch (_) {}
		}
		for (const mod of modules) {
			const exp = mod && mod.exports;
			if (!exp || (typeof exp !== "object" && typeof exp !== "function")) continue;
			if (exp.messagesLoader) continue;
			try {
				if (sigCheck(exp)) return { value: exp, mode: "signature" };
			} catch (_) {}
			try {
				for (const key of Object.keys(exp)) {
					const val = exp[key];
					if (val && !val.messagesLoader && (typeof val === "object" || typeof val === "function")) {
						try {
							if (sigCheck(val)) return { value: val, mode: "signature" };
						} catch (_) {}
					}
				}
			} catch (_) {}
		}
		if (Array.isArray(fluxNodes)) {
			for (const candidate of fluxNodes) {
				try {
					if (candidate && sigCheck(candidate)) {
						return { value: candidate, mode: "flux-graph" };
					}
				} catch (_) {}
			}
		}
		return { value: null, mode: "missing" };
	}

	function collectFluxStores(dispatcher) {
		const stores = [];
		try {
			const nodes = dispatcher?._dependencyGraph?.nodes;
			if (nodes && typeof nodes === "object") {
				for (const node of Object.values(nodes)) {
					if (node?.actionHandler) stores.push(node.actionHandler);
					if (node?.store) stores.push(node.store);
				}
			}
			const interceptors = dispatcher?._interceptors;
			if (Array.isArray(interceptors)) {
				for (const item of interceptors) {
					if (item && typeof item === "object") stores.push(item);
				}
			}
		} catch (_) {}
		return stores;
	}

	function buildFetchApiAdapter(modules) {
		const tokenMod = findExport(
			modules,
			() => null,
			v => typeof v?.getToken === "function" && typeof v?.setToken === "function",
			null
		);
		if (!tokenMod.value) return null;

		const getToken = () => {
			try { return tokenMod.value.getToken(); } catch (_) { return null; }
		};

		const request = async (method, opts) => {
			const url = opts?.url?.startsWith("http")
				? opts.url
				: "https://discord.com/api/v9" + (opts?.url || "");
			const token = getToken();
			if (!token) throw new Error("Discord session token unavailable (please log in).");
			const res = await fetch(url, {
				method,
				headers: {
					"Authorization": token,
					"Content-Type": "application/json"
				},
				body: opts?.body != null ? JSON.stringify(opts.body) : undefined
			});
			let body = null;
			try { body = await res.json(); } catch (_) {}
			if (!res.ok) {
				const err = new Error(body?.message || ("HTTP " + res.status));
				err.status = res.status;
				err.body = body;
				throw err;
			}
			return { status: res.status, body };
		};

		return {
			get: (opts) => request("GET", opts),
			post: (opts) => request("POST", opts),
			put: (opts) => request("PUT", opts),
			patch: (opts) => request("PATCH", opts),
			del: (opts) => request("DELETE", opts)
		};
	}

	function resolveDiscordModules() {
		if (typeof webpackChunkdiscord_app === "undefined") {
			return { ready: false, reason: "NO_WEBPACK" };
		}

		let wpRequire;
		try {
			wpRequire = webpackChunkdiscord_app.push([[Symbol()], {}, r => r]);
			webpackChunkdiscord_app.pop();
		} catch (_) {
			return { ready: false, reason: "WEBPACK_PUSH_FAILED" };
		}

		if (!wpRequire || !wpRequire.c) {
			return { ready: false, reason: "NO_MODULE_CACHE" };
		}

		const modules = Object.values(wpRequire.c);

		const dispatcherRes = findExport(
			modules,
			m => m?.exports?.h?.__proto__?.flushWaitQueue ? m.exports.h : null,
			v => typeof v?.flushWaitQueue === "function" && typeof v?.dispatch === "function" && typeof v?.subscribe === "function",
			null
		);

		const fluxStores = dispatcherRes.value ? collectFluxStores(dispatcherRes.value) : [];

		const questsRes = findExport(
			modules,
			m => m?.exports?.A?.__proto__?.getQuest ? m.exports.A : null,
			v => typeof v?.getQuest === "function" && (v?.quests != null || safeProps(v).includes("getQuest")),
			fluxStores
		);
		const gameRes = findExport(
			modules,
			m => m?.exports?.Ay?.getRunningGames ? m.exports.Ay : null,
			v => typeof v?.getRunningGames === "function" && typeof v?.getGameForPID === "function",
			fluxStores
		);
		const streamRes = findExport(
			modules,
			m => m?.exports?.A?.__proto__?.getStreamerActiveStreamMetadata ? m.exports.A : null,
			v => typeof v?.getStreamerActiveStreamMetadata === "function",
			fluxStores
		);
		const channelRes = findExport(
			modules,
			m => m?.exports?.A?.__proto__?.getAllThreadsForParent ? m.exports.A : null,
			v => typeof v?.getAllThreadsForParent === "function" && typeof v?.getSortedPrivateChannels === "function",
			fluxStores
		);
		const guildChannelRes = findExport(
			modules,
			m => m?.exports?.A?.__proto__?.getSFWDefaultChannel ? m.exports.A : null,
			v => typeof v?.getSFWDefaultChannel === "function" && typeof v?.getAllGuilds === "function",
			fluxStores
		);

		let apiRes = findExport(
			modules,
			m => m?.exports?.Bo?.get && m?.exports?.Bo?.post ? m.exports.Bo : null,
			v => typeof v?.get === "function" &&
				typeof v?.post === "function" &&
				typeof v?.put === "function" &&
				typeof v?.patch === "function" &&
				typeof v?.del === "function" &&
				(typeof v?.getAPIBaseURL === "function" || typeof v?.setAwaitOnlineCallback === "function"),
			null
		);
		if (!apiRes.value) {
			apiRes = findExport(
				modules,
				() => null,
				v => typeof v?.get === "function" &&
					typeof v?.post === "function" &&
					typeof v?.put === "function" &&
					typeof v?.patch === "function" &&
					typeof v?.del === "function",
				null
			);
		}
		if (!apiRes.value) {
			const adapter = buildFetchApiAdapter(modules);
			if (adapter) {
				apiRes = { value: adapter, mode: "fetch-adapter" };
			}
		}

		const gameActionsRes = findExport(
			modules,
			() => null,
			v => typeof v === "object" && hasOwnFn(v, "launch") && hasOwnFn(v, "launchGame") && hasOwnFn(v, "deleteEntry"),
			null
		);

		const navRes = findExport(
			modules,
			() => null,
			v => typeof v === "function" && Function.prototype.toString.call(v).includes("transitionTo - Transitioning to"),
			null
		);

		let enrollRes = { value: null, mode: "missing" };
		try {
			const isEnrollFn = v => typeof v === "function" && Function.prototype.toString.call(v).includes("QUESTS_ENROLL_BEGIN");
			enrollRes = findExport(
				modules,
				m => (typeof m?.exports?.Oy === "function" && isEnrollFn(m.exports.Oy)) ? m.exports.Oy : null,
				isEnrollFn,
				null
			);
		} catch (_) {}

		const cache = window.__QSTUDIO_MODCACHE__ = window.__QSTUDIO_MODCACHE__ || {};

		let claimRes = cache.claimFn ? { value: cache.claimFn, mode: "cached" } : { value: null, mode: "missing" };
		try {
			const isClaimFn = v => typeof v === "function" && Function.prototype.toString.call(v).includes("QUESTS_CLAIM_REWARD_BEGIN");
			if (!claimRes.value) {
				claimRes = findExport(
					modules,
					m => (typeof m?.exports?.UA === "function" && isClaimFn(m.exports.UA)) ? m.exports.UA : null,
					isClaimFn,
					null
				);
			}
			if (!claimRes.value && wpRequire.m) {
				for (const id of Object.keys(wpRequire.m)) {
					try {
						const src = wpRequire.m[id]?.toString?.() || "";
						if (!src.includes("QUESTS_CLAIM_REWARD_BEGIN")) continue;
						const exp = wpRequire(id);
						if (!exp || (typeof exp !== "object" && typeof exp !== "function")) continue;
						if (isClaimFn(exp)) {
							claimRes = { value: exp, mode: "signature" };
							break;
						}
						for (const val of Object.values(exp)) {
							if (isClaimFn(val)) {
								claimRes = { value: val, mode: "signature" };
								break;
							}
						}
						if (claimRes.value) break;
					} catch (_) {}
				}
			}
			if (claimRes.value) cache.claimFn = claimRes.value;
		} catch (_) {}

		let claimModals = cache.claimModals || null;
		try {
			const findModalsFromExp = (exp) => {
				if (!exp || exp.messagesLoader || typeof exp !== "object") return null;
				const out = {};
				for (const fn of Object.values(exp)) {
					if (typeof fn !== "function") continue;
					const s = Function.prototype.toString.call(fn);
					if (fn.length === 1 && /quest:[a-zA-Z0-9_$]+,sourceQuestContent:[a-zA-Z0-9_$]+,questSeriesHero:/.test(s)) {
						out.generic = fn;
					} else if (fn.length >= 3 && /initialQuest:[a-zA-Z0-9_$]+,sourceQuestContent:[a-zA-Z0-9_$]+,questSeriesHero:[a-zA-Z0-9_$]+,location:/.test(s)) {
						out.orbs = fn;
					} else if (fn.length >= 3 && /initialQuest:[a-zA-Z0-9_$]+,sourceQuestContent:[a-zA-Z0-9_$]+,location:[a-zA-Z0-9_$]+,preview:/.test(s)) {
						out.collectible = fn;
					} else if (fn.length >= 3 && /initialQuest:[a-zA-Z0-9_$]+,location:[a-zA-Z0-9_$]+,sourceQuestContent:[a-zA-Z0-9_$]+,questSeriesHero:/.test(s)) {
						out.inGame = fn;
					}
				}
				return (out.orbs || out.collectible || out.inGame || out.generic) ? out : null;
			};
			if (!claimModals && wpRequire.m) {
				for (const id of Object.keys(wpRequire.m)) {
					try {
						const mSrc = wpRequire.m[id]?.toString?.() || "";
						if (!mSrc.includes("questSeries?.rewardQuest")) continue;
						claimModals = findModalsFromExp(wpRequire(id));
						if (claimModals) break;
					} catch (_) {}
				}
			}
			if (claimModals) cache.claimModals = claimModals;
		} catch (_) {}

		const status = {
			QuestsStore: questsRes.mode,
			api: apiRes.mode,
			FluxDispatcher: dispatcherRes.mode,
			RunningGameStore: gameRes.mode,
			ApplicationStreamingStore: streamRes.mode,
			ChannelStore: channelRes.mode,
			GuildChannelStore: guildChannelRes.mode,
			GamesActionCreators: gameActionsRes.mode
		};

		const ready = Boolean((questsRes.value || apiRes.value) && apiRes.value && dispatcherRes.value);
		return {
			ready,
			moduleCount: modules.length,
			status,
			mods: {
				QuestsStore: questsRes.value,
				api: apiRes.value,
				FluxDispatcher: dispatcherRes.value,
				RunningGameStore: gameRes.value,
				ApplicationStreamingStore: streamRes.value,
				ChannelStore: channelRes.value,
				GuildChannelStore: guildChannelRes.value,
				GamesActionCreators: gameActionsRes.value,
				navFn: navRes.value,
				enrollFn: enrollRes.value,
				claimFn: claimRes.value,
				claimModals
			}
		};
	}

	function getTaskConfig(quest) {
		const cfg = quest?.config;
		if (!cfg) return null;
		if (cfg.taskConfig?.tasks) return cfg.taskConfig;
		if (cfg.taskConfigV2?.tasks) return cfg.taskConfigV2;
		for (const val of Object.values(cfg)) {
			if (val && typeof val === "object" && val.tasks && typeof val.tasks === "object") {
				return val;
			}
		}
		return null;
	}

	function extractRewardName(quest) {
		try {
			const msg = quest?.config?.messages;
			if (msg?.rewardName) return msg.rewardName;
			const rewards = quest?.config?.rewardsConfig?.rewards;
			if (Array.isArray(rewards) && rewards.length > 0) {
				return rewards[0]?.messages?.name || rewards[0]?.name || "Discord Quest Reward";
			}
		} catch (_) {}
		return "Quest Reward";
	}

	function extractClaimPlatform(quest) {
		try {
			const platforms = quest?.config?.rewardsConfig?.platforms;
			if (Array.isArray(platforms) && platforms.length > 0) {
				return platforms[0];
			}
		} catch (_) {}
		return 0;
	}

	function normalizeQuest(quest, activeQuestId) {
		const taskConfig = getTaskConfig(quest);
		const tasks = taskConfig?.tasks ?? {};
		const taskKeys = Object.keys(tasks);
		const taskName = TASK_PRIORITY_LIST.find(t => tasks[t] != null) ?? taskKeys[0] ?? "UNKNOWN";
		const taskData = tasks[taskName] ?? {};
		const secondsNeeded = Number(taskData.target ?? 0);
		const userStatus = quest?.userStatus ?? quest?.user_status ?? {};
		const rawProgress = userStatus?.progress?.[taskName]?.value ?? userStatus?.streamProgressSeconds ?? 0;
		const secondsDone = Math.min(secondsNeeded || rawProgress, Math.floor(Number(rawProgress) || 0));
		const completedAt = userStatus?.completedAt ?? userStatus?.completed_at ?? null;
		const claimedAt = userStatus?.claimedAt ?? userStatus?.claimed_at ?? null;
		const enrolledAt = userStatus?.enrolledAt ?? userStatus?.enrolled_at ?? null;
		const expiresAt = quest?.config?.expiresAt ?? quest?.config?.expires_at ?? null;
		const expired = expiresAt ? new Date(expiresAt).getTime() <= Date.now() : false;
		const supported = SUPPORTED_TASKS.includes(taskName);
		const interactive = INTERACTIVE_TASKS.includes(taskName);
		const isStepTask = ACHIEVEMENT_TASKS.includes(taskName);
		const taskTitle = taskData?.messages?.taskTitle ?? taskData?.messages?.task_title ?? "";
		const taskDescription = taskData?.messages?.taskDescription ?? taskData?.messages?.task_description ?? "";

		let st = "ready";
		if (claimedAt) st = "claimed";
		else if (completedAt) st = "completed";
		else if (expired) st = "expired";
		else if (activeQuestId && quest.id === activeQuestId) st = "running";
		else if (state?.watchingActivityId && quest.id === state.watchingActivityId) st = "activity_live";
		else if (!supported && interactive) st = "interactive";
		else if (!supported) st = "unsupported";
		else if (enrolledAt) st = "enrolled";

		return {
			id: quest.id,
			questName: quest?.config?.messages?.questName || quest?.config?.messages?.quest_name || quest?.config?.application?.name || "Unnamed Quest",
			applicationName: quest?.config?.application?.name || "",
			applicationId: quest?.config?.application?.id ?? taskData?.applications?.[0]?.id ?? null,
			rewardName: extractRewardName(quest),
			claimPlatform: extractClaimPlatform(quest),
			taskName,
			taskTitle,
			taskDescription,
			supported,
			interactive,
			isStepTask,
			secondsNeeded,
			secondsDone: completedAt ? secondsNeeded : secondsDone,
			enrolledAt,
			completedAt,
			claimedAt,
			expiresAt,
			expired,
			state: st
		};
	}

	async function readRawQuests(mods) {
		const raw = mods.QuestsStore?.quests;
		let list = [];
		if (raw instanceof Map) {
			list = [...raw.values()];
		} else if (Array.isArray(raw)) {
			list = raw;
		} else if (raw && typeof raw === "object") {
			list = Object.values(raw);
		}

		if (list.length === 0 && mods.api) {
			try {
				const res = await mods.api.get({ url: "/quests/@me" });
				if (Array.isArray(res?.body?.quests)) {
					list = res.body.quests;
				}
			} catch (_) {}
		}
		return list;
	}

	const state = {
		initialized: true,
		running: false,
		stopFlag: false,
		skipFlag: false,
		activeQuestId: null,
		cleanups: [],
		mods: null,
		moduleStatus: null,
		moduleCount: 0,
		lastAppPing: Date.now(),
		watchdogTimer: null,
		subscribedClaimSync: false,
		watchingActivityId: null,
		activityWatchCleanup: null,
		watchingAutoChain: false,
		watchingAutoClaim: true
	};
	window.__QSTUDIO__ = state;
	window.__QSTUDIO_ORIG__ = window.__QSTUDIO_ORIG__ || {};

	function ensureOriginalsSaved(mods) {
		const orig = window.__QSTUDIO_ORIG__;
		if (mods?.RunningGameStore && !orig.getRunningGames) {
			orig.getRunningGames = mods.RunningGameStore.getRunningGames;
			orig.getGameForPID = mods.RunningGameStore.getGameForPID;
		}
		if (mods?.ApplicationStreamingStore && !orig.getStreamerActiveStreamMetadata) {
			orig.getStreamerActiveStreamMetadata = mods.ApplicationStreamingStore.getStreamerActiveStreamMetadata;
		}
	}

	function restoreOriginalStores() {
		const orig = window.__QSTUDIO_ORIG__;
		const mods = state.mods;
		if (mods?.RunningGameStore && orig.getRunningGames) {
			try {
				mods.RunningGameStore.getRunningGames = orig.getRunningGames;
				if (orig.getGameForPID) mods.RunningGameStore.getGameForPID = orig.getGameForPID;
				const currentReal = orig.getRunningGames.call(mods.RunningGameStore) || [];
				if (state.activeFakeGame && mods.FluxDispatcher) {
					mods.FluxDispatcher.dispatch({
						type: "RUNNING_GAMES_CHANGE",
						removed: [state.activeFakeGame],
						added: [],
						games: currentReal
					});
				}
			} catch (_) {}
			state.activeFakeGame = null;
		}
		if (mods?.ApplicationStreamingStore && orig.getStreamerActiveStreamMetadata) {
			try {
				mods.ApplicationStreamingStore.getStreamerActiveStreamMetadata = orig.getStreamerActiveStreamMetadata;
			} catch (_) {}
		}
	}

	state.ping = () => {
		state.lastAppPing = Date.now();
		return true;
	};

	const sleep = (ms) => new Promise(resolve => {
		let settled = false;
		const cleanupFn = () => {
			clearTimeout(timer);
			done();
		};
		const done = () => {
			if (!settled) {
				settled = true;
				const idx = state.cleanups.indexOf(cleanupFn);
				if (idx >= 0) state.cleanups.splice(idx, 1);
				resolve();
			}
		};
		const timer = setTimeout(done, ms);
		state.cleanups.push(cleanupFn);
	});

	function log(tag, text) {
		emit("LOG", { tag, text });
	}

	function runAllCleanups() {
		while (state.cleanups.length > 0) {
			const fn = state.cleanups.pop();
			try { fn(); } catch (_) {}
		}
	}

	function startLiveTicker(questId, initialSeconds, secondsNeeded, waitForHeartbeat = false) {
		let confirmedSeconds = Math.max(0, Math.floor(initialSeconds || 0));
		let current = confirmedSeconds;
		let confirmed = !waitForHeartbeat;
		const maxCap = Math.max(0, secondsNeeded - 1);
		const interval = setInterval(() => {
			if (state.stopFlag || state.skipFlag || state.activeQuestId !== questId) {
				clearInterval(interval);
				return;
			}
			if (!confirmed) return;
			const driftCap = Math.min(maxCap, confirmedSeconds + 55);
			if (current < driftCap) {
				current += 1;
				emit("QUEST_PROGRESS", {
					questId,
					secondsDone: current,
					secondsNeeded,
					state: "running"
				});
			}
		}, 1000);

		const stopTicker = () => clearInterval(interval);
		state.cleanups.push(stopTicker);
		return {
			sync: (realSec) => {
				const floored = Math.min(secondsNeeded, Math.floor(realSec || 0));
				confirmedSeconds = floored;
				current = floored;
				confirmed = true;
			},
			stop: stopTicker
		};
	}

	function getClaimFunctionLive() {
		if (typeof state.mods?.claimFn === "function") return state.mods.claimFn;
		try {
			const resolved = resolveDiscordModules();
			if (resolved?.mods?.claimFn) {
				if (state.mods) state.mods.claimFn = resolved.mods.claimFn;
				return resolved.mods.claimFn;
			}
		} catch (_) {}
		return null;
	}

	async function claimQuestReward(questId, questName, platform, afterCompletion = false, showWarnToast = false, allowModalFallback = false) {
		const api = state.mods?.api;
		const claimFn = getClaimFunctionLive();
		if (!api && !claimFn) return false;

		if (afterCompletion) {
			await sleep(1400);
		}

		const QuestsStore = state.mods?.QuestsStore;
		const quest = QuestsStore?.getQuest?.(questId);
		if (quest?.userStatus?.claimedAt) {
			emit("QUEST_CLAIMED", { questId, claimedAt: quest.userStatus.claimedAt });
			return true;
		}

		const rewards = quest?.config?.rewardsConfig?.rewards || [];
		const isOrb = rewards.some(r => r && r.type === 4);
		const plat = isOrb ? 0 : (typeof platform === "number" ? platform : 0);
		const loc = 11;
		let lastErr = null;

		log("CLAIM", "Attempting to claim reward for: " + questName + "...");

		for (let attempt = 0; attempt < 2; attempt++) {
			if (state.stopFlag) return false;
			try {
				let claimedAt = null;
				if (claimFn) {
					const res = await claimFn(questId, plat, loc);
					if (Array.isArray(res?.errors) && res.errors.length > 0) {
						const errObj = new Error(String(res.errors[0]?.message || res.errors[0] || "Claim rejected"));
						errObj.body = { errors: res.errors };
						throw errObj;
					}
					await sleep(250);
					const updated = QuestsStore?.getQuest?.(questId);
					claimedAt = updated?.userStatus?.claimedAt || new Date().toISOString();
				} else {
					const res = await api.post({
						url: "/quests/" + questId + "/claim-reward",
						body: {
							platform: plat,
							location: loc,
							is_targeted: false,
							metadata_sealed: null,
							traffic_metadata_sealed: quest?.trafficMetadataSealed ?? null
						}
					});
					claimedAt = res?.body?.claimed_at || res?.body?.user_status?.claimed_at || new Date().toISOString();
				}
				log("CLAIMED", "Reward claimed automatically for: " + questName + "!");
				emit("QUEST_CLAIMED", { questId, claimedAt });
				emit("TOAST", { level: "success", text: "Claimed reward for " + questName + "!" });
				return true;
			} catch (err) {
				lastErr = err;
				const body = err?.body || {};
				const errText = String(body.message || err?.message || err || "");
				if (body.captcha_key || body.captcha_sitekey || errText.toLowerCase().includes("captcha")) {
					log("CLAIM", "Verification needed to claim " + questName + "; opening Discord claim modal...");
					if (allowModalFallback && quest && openRewardModalInDiscord(quest)) {
						emit("TOAST", { level: "success", text: "Opened Discord verification/claim modal for " + questName + "." });
						return false;
					}
					if (showWarnToast) emit("TOAST", { level: "warn", text: "Verification required to claim " + questName + ". Click 'Claim Reward'." });
					return false;
				}
				if (err?.status === 429 && attempt === 0) {
					const waitMs = Math.min(5000, Math.max(1000, (Number(body.retry_after) || 2) * 1000));
					await sleep(waitMs);
					continue;
				}
				break;
			}
		}

		if (allowModalFallback && quest) {
			const opened = openRewardModalInDiscord(quest);
			if (opened) {
				log("CLAIM", "Opened native Discord claim dialog for: " + questName);
				await sleep(2500);
				const updated = QuestsStore?.getQuest?.(questId);
				if (updated?.userStatus?.claimedAt) {
					log("CLAIMED", "Reward claimed via Discord dialog for: " + questName + "!");
					emit("QUEST_CLAIMED", { questId, claimedAt: updated.userStatus.claimedAt });
					emit("TOAST", { level: "success", text: "Claimed reward for " + questName + "!" });
					return true;
				}
				return false;
			}
		}

		const lastBody = lastErr?.body || {};
		const detail = lastBody.message || lastErr?.message || lastErr || "unknown error";
		const msg = (lastErr?.status === 403 || lastBody.code === 10008)
			? ("Completed " + questName + "! Click 'Claim Reward' to claim in Discord.")
			: ("Could not auto-claim " + questName + " (" + detail + "). Click 'Claim Reward' to claim in Discord.");
		log("CLAIM", msg);
		if (showWarnToast) emit("TOAST", { level: "warn", text: msg });
		return false;
	}

	function openRewardModalInDiscord(quest) {
		try {
			const modals = state.mods?.claimModals;
			if (!modals || !quest) return false;
			const rewards = quest?.config?.rewardsConfig?.rewards || [];
			const isOrb = rewards.some(r => r && r.type === 4);
			const isCollectible = rewards.some(r => r && r.type === 3);
			const isInGame = rewards.some(r => r && r.type === 2);
			if (isOrb && typeof modals.orbs === "function") {
				modals.orbs(quest, 11, 11);
				return true;
			}
			if (isCollectible && typeof modals.collectible === "function") {
				modals.collectible(quest, 11, 11, false);
				return true;
			}
			if (isInGame && typeof modals.inGame === "function") {
				modals.inGame(quest, 11, 11);
				return true;
			}
			if (typeof modals.generic === "function") {
				modals.generic({ quest, sourceQuestContent: 11, location: 11 });
				return true;
			}
		} catch (_) {}
		return false;
	}

	async function ensureEnrolled(quest, mods, autoEnroll = true) {
		const QuestsStore = mods?.QuestsStore;
		const api = mods?.api;
		let current = QuestsStore?.getQuest?.(quest.id) || quest;
		let info = normalizeQuest(current, state.activeQuestId);
		if (info.enrolledAt) {
			return { quest: current, info, enrolled: true };
		}
		if (!autoEnroll) {
			return { quest: current, info, enrolled: false };
		}
		log("ENROLL", "Accepting quest: " + info.questName);
		try {
			let enrollBody = null;
			if (typeof mods?.enrollFn === "function") {
				const r = await mods.enrollFn(current.id, { questContent: 11 });
				enrollBody = r?.userStatus ?? null;
			} else if (api) {
				const r = await api.post({
					url: "/quests/" + current.id + "/enroll",
					body: { location: 11, is_targeted: false, metadata_raw: null }
				});
				enrollBody = r?.body ?? null;
			}
			await sleep(1200);
			if (state.stopFlag) return { quest: current, info, enrolled: false };
			const refreshed = QuestsStore?.getQuest?.(current.id);
			if (refreshed) {
				current = refreshed;
			} else if (enrollBody) {
				current = { ...current, userStatus: enrollBody };
			}
			info = normalizeQuest(current, state.activeQuestId);
			return { quest: current, info, enrolled: true };
		} catch (err) {
			log("ERROR", "Enroll failed for " + info.questName + ": " + (err?.message ?? err));
			return { quest: current, info, enrolled: false };
		}
	}

	function stopActivityWatcher(emitUpdate = true) {
		if (typeof state.activityWatchCleanup === "function") {
			try { state.activityWatchCleanup(); } catch (_) {}
		}
		state.activityWatchCleanup = null;
		const hadWatch = state.watchingActivityId != null;
		state.watchingActivityId = null;
		state.watchingAutoChain = false;
		if (emitUpdate && hadWatch) {
			emit("STATE", { running: state.running, activeQuestId: state.activeQuestId, watchingActivityId: null });
		}
	}

	state.openQuestsInDiscord = (questId = null) => {
		try {
			const targetPath = questId ? ("/quest-home#" + questId) : "/quest-home";
			if (typeof state.mods?.navFn === "function") {
				state.mods.navFn(targetPath);
				return true;
			}
			if (window.location && !window.location.pathname.includes("/quest-home")) {
				window.history.pushState({}, "", targetPath);
				window.dispatchEvent(new PopStateEvent("popstate"));
			}
		} catch (_) {}
		return true;
	};

	state.launchActivityQuest = async (questId, autoChain = false, options = {}) => {
		if (!state.mods) {
			const scanRes = await state.scan();
			if (!scanRes.ready) return false;
		}
		const mods = state.mods;
		const rawQuests = await readRawQuests(mods);
		let quest = rawQuests.find(q => q.id === questId);
		if (!quest) {
			log("ERROR", "Quest not found: " + questId);
			return false;
		}
		let info = normalizeQuest(quest, null);
		if (info.completedAt) {
			if (!info.claimedAt) {
				await claimQuestReward(info.id, info.questName, info.claimPlatform, false);
				await state.scan();
			}
			return true;
		}

		stopActivityWatcher(false);

		const enrolled = await ensureEnrolled(quest, mods, options.autoEnroll !== false);
		if (!enrolled.enrolled) return false;
		quest = enrolled.quest;
		info = enrolled.info;

		let launched = false;
		if (info.applicationId && typeof mods?.GamesActionCreators?.launch === "function") {
			try {
				log("ACTIVITY", "Launching Discord Activity for " + info.questName + "...");
				const res = await mods.GamesActionCreators.launch({
					applicationId: info.applicationId,
					analyticsLocations: []
				});
				launched = res !== false;
			} catch (err) {
				log("WARN", "Direct Activity launch failed (" + (err?.message || err) + "); opening Quests page...");
			}
		}

		if (!launched) {
			state.openQuestsInDiscord(info.id);
		}

		state.watchingActivityId = info.id;
		state.watchingAutoChain = !!autoChain;
		state.watchingAutoClaim = options.autoClaim !== false;
		emit("STATE", { running: state.running, activeQuestId: state.activeQuestId, watchingActivityId: info.id });
		emit("TOAST", {
			level: "success",
			text: "Launched " + info.questName + "! Play the Activity in Discord (" + info.secondsDone + "/" + info.secondsNeeded + " steps); Quest Studio will claim & continue automatically."
		});
		log("ACTIVITY", "Watching live progress for " + info.questName + " (" + info.secondsDone + "/" + info.secondsNeeded + " steps).");

		let lastProgress = info.secondsDone;
		let finished = false;
		let timerId = null;
		let tickCount = 0;

		const checkQuestUpdate = async (forceApi = false) => {
			if (finished || state.watchingActivityId !== info.id) return;
			let qObj = mods.QuestsStore?.getQuest?.(info.id);
			if ((!qObj || forceApi) && mods.api) {
				try {
					const me = await mods.api.get({ url: "/quests/@me" });
					qObj = (me?.body?.quests || []).find(x => x.id === info.id) || qObj;
				} catch (_) {}
			}
			if (!qObj) return;
			const cur = normalizeQuest(qObj, null);
			if (cur.secondsDone !== lastProgress) {
				lastProgress = cur.secondsDone;
				log("ACTIVITY", cur.questName + ": " + cur.secondsDone + " / " + cur.secondsNeeded + " steps");
				emit("QUEST_PROGRESS", {
					questId: cur.id,
					secondsDone: cur.secondsDone,
					secondsNeeded: cur.secondsNeeded,
					state: cur.completedAt ? "completed" : "activity_live"
				});
			}
			if (cur.completedAt) {
				finished = true;
				const shouldChain = state.watchingAutoChain;
				const shouldClaim = state.watchingAutoClaim;
				stopActivityWatcher(true);
				log("DONE", "Completed interactive quest: " + cur.questName);
				emit("QUEST_DONE", { questId: cur.id, secondsDone: cur.secondsNeeded, secondsNeeded: cur.secondsNeeded });
				if (shouldClaim) {
					await claimQuestReward(cur.id, cur.questName, cur.claimPlatform, true, false, true);
				}
				await state.scan();
				if (shouldChain && !state.stopFlag) {
					const latestAll = await readRawQuests(mods);
					const nextAct = latestAll
						.map(x => normalizeQuest(x, null))
						.find(x => x.id !== cur.id && x.interactive && !x.completedAt && !x.expired);
					if (nextAct) {
						log("QUEUE", "Launching next interactive quest (1-by-1): " + nextAct.questName);
						await new Promise(r => setTimeout(r, 1500));
						await state.launchActivityQuest(nextAct.id, true, options);
					} else {
						log("ALL_DONE", "All interactive Activity quests finished!");
						emit("TOAST", { level: "success", text: "All interactive Activity quests finished!" });
					}
				}
			}
		};

		const onStatusUpdate = (ev) => {
			if (ev?.user_status?.quest_id === info.id || ev?.userStatus?.questId === info.id) {
				checkQuestUpdate(false);
			}
		};
		try {
			mods.FluxDispatcher?.subscribe?.("QUESTS_USER_STATUS_UPDATE", onStatusUpdate);
		} catch (_) {}

		timerId = setInterval(() => {
			tickCount += 1;
			checkQuestUpdate(tickCount % 6 === 0);
		}, 2500);

		state.activityWatchCleanup = () => {
			if (timerId) clearInterval(timerId);
			try { mods.FluxDispatcher?.unsubscribe?.("QUESTS_USER_STATUS_UPDATE", onStatusUpdate); } catch (_) {}
		};

		return true;
	};

	state.startActivityQueue = async (options = {}) => {
		if (!state.mods) {
			const scanRes = await state.scan();
			if (!scanRes.ready) return false;
		}
		const rawQuests = await readRawQuests(state.mods);
		const actList = rawQuests
			.map(q => normalizeQuest(q, null))
			.filter(info => info.interactive && !info.completedAt && !info.expired);
		if (actList.length === 0) {
			log("IDLE", "No incomplete interactive Activity quests remaining.");
			return false;
		}
		log("QUEUE", "Starting interactive Activity queue (" + actList.length + " quest(s), 1-by-1)...");
		return await state.launchActivityQuest(actList[0].id, true, options);
	};

	state.skipActivityQuest = async () => {
		const curId = state.watchingActivityId;
		if (!curId) return false;
		stopActivityWatcher(true);
		const rawQuests = await readRawQuests(state.mods);
		const nextAct = rawQuests
			.map(q => normalizeQuest(q, null))
			.find(info => info.id !== curId && info.interactive && !info.completedAt && !info.expired);
		if (nextAct) {
			log("SKIP", "Moving to next Activity quest: " + nextAct.questName);
			return await state.launchActivityQuest(nextAct.id, true, { autoClaim: state.watchingAutoClaim });
		}
		log("SKIP", "Skipped Activity quest; no more interactive quests remaining.");
		await state.scan();
		return true;
	};

	state.claim = async (questId, openOnFail = false) => {
		if (!state.mods) {
			const scanRes = await state.scan();
			if (!scanRes.ready) return false;
		}
		const rawQuests = await readRawQuests(state.mods);
		const quest = rawQuests.find(q => q.id === questId);
		const info = quest ? normalizeQuest(quest, null) : { questName: questId, claimPlatform: 0 };

		const ok = await claimQuestReward(questId, info.questName, info.claimPlatform, false, false, false);
		if (ok) {
			await state.scan();
			return true;
		}
		if (openOnFail && quest) {
			const modalOpened = openRewardModalInDiscord(quest);
			if (modalOpened) {
				emit("TOAST", { level: "success", text: "Opened Discord claim dialog for " + info.questName + "." });
				await sleep(2200);
				await state.scan();
				return false;
			}
			state.openQuestsInDiscord(questId);
			emit("TOAST", { level: "success", text: "Opening Discord Quests for " + info.questName + "..." });
			emit("CLAIM_MANUAL_REQUIRED", { questId });
		}
		return false;
	};

	state.stop = () => {
		state.stopFlag = true;
		state.skipFlag = false;
		if (state.watchdogTimer) {
			clearInterval(state.watchdogTimer);
			state.watchdogTimer = null;
		}
		stopActivityWatcher(false);
		runAllCleanups();
		restoreOriginalStores();
		state.running = false;
		state.activeQuestId = null;
		emit("STATE", { running: false, activeQuestId: null, watchingActivityId: null });
		return true;
	};

	state.skipCurrent = () => {
		if (!state.running) return false;
		state.skipFlag = true;
		runAllCleanups();
		log("SKIP", "Skipped current quest; moving to next...");
		return true;
	};

	state.scan = async () => {
		const resolved = resolveDiscordModules();
		if (!resolved.ready) {
			emit("NOT_READY", { reason: resolved.reason, status: resolved.status || null });
			return { ready: false, reason: resolved.reason };
		}
		state.mods = resolved.mods;
		state.moduleStatus = resolved.status;
		state.moduleCount = resolved.moduleCount || 0;
		ensureOriginalsSaved(resolved.mods);
		if (!state.subscribedClaimSync && resolved.mods?.FluxDispatcher?.subscribe) {
			state.subscribedClaimSync = true;
			try {
				resolved.mods.FluxDispatcher.subscribe("QUESTS_CLAIM_REWARD_SUCCESS", (d) => {
					if (d?.questId) {
						emit("QUEST_CLAIMED", { questId: d.questId, claimedAt: new Date().toISOString() });
					}
				});
			} catch (_) {}
		}
		emit("MODULE_STATUS", { status: resolved.status, moduleCount: state.moduleCount });

		const rawQuests = await readRawQuests(resolved.mods);
		const normalized = rawQuests.map(q => normalizeQuest(q, state.activeQuestId));
		emit("QUEST_LIST", { quests: normalized });
		return { ready: true, count: normalized.length };
	};

	state.diagnose = async () => {
		const res = await state.scan();
		let apiHealth = "untested";
		if (state.mods?.api) {
			try {
				const me = await state.mods.api.get({ url: "/quests/@me" });
				apiHealth = Array.isArray(me?.body?.quests) ? "ok (" + me.body.quests.length + " quests)" : "ok";
			} catch (e) {
				apiHealth = "error: " + (e?.message || e);
			}
		}
		const isApp = typeof DiscordNative !== "undefined";
		log("DIAG", "Modules scanned=" + state.moduleCount + " | API=/quests/@me -> " + apiHealth + " | DesktopNative=" + isApp);
		return { ...res, apiHealth, isApp, moduleStatus: state.moduleStatus };
	};

	state.start = async (options = {}) => {
		if (state.running) {
			return "ALREADY_RUNNING";
		}

		stopActivityWatcher(false);

		const scanRes = await state.scan();
		if (!scanRes.ready) {
			return "NOT_READY";
		}

		const {
			autoEnroll = true,
			autoClaim = true,
			autoLaunchActivities = true,
			enabledTasks = SUPPORTED_TASKS,
			targetQuestIds = null
		} = options;

		const mods = state.mods;
		const {
			QuestsStore,
			api,
			FluxDispatcher,
			RunningGameStore,
			ApplicationStreamingStore,
			ChannelStore,
			GuildChannelStore
		} = mods;

		state.running = true;
		state.stopFlag = false;
		state.activeQuestId = null;
		state.lastAppPing = Date.now();
		if (state.watchdogTimer) clearInterval(state.watchdogTimer);
		state.watchdogTimer = setInterval(() => {
			if (!state.running) {
				clearInterval(state.watchdogTimer);
				state.watchdogTimer = null;
				return;
			}
			if (Date.now() - state.lastAppPing > 10000) {
				log("STOPPED", "Quest Studio closed or disconnected; stopping active quest spoof.");
				state.stop();
			}
		}, 2000);
		emit("STATE", { running: true, activeQuestId: null });

		(async () => {
			try {
				const rawQuests = await readRawQuests(mods);
				const isApp = typeof DiscordNative !== "undefined";

				let queue = rawQuests.filter(q => {
					const info = normalizeQuest(q, null);
					if (info.completedAt || info.expired || !info.supported) return false;
					if (!enabledTasks.includes(info.taskName)) return false;
					if (Array.isArray(targetQuestIds) && targetQuestIds.length > 0 && !targetQuestIds.includes(info.id)) {
						return false;
					}
					return true;
				});

				// Run quick quests (Video / Activity) BEFORE long 15-min Desktop Game / Stream quests
				const taskPriority = (t) => {
					if (t === "WATCH_VIDEO" || t === "WATCH_VIDEO_ON_MOBILE") return 0;
					if (t === "PLAY_ACTIVITY") return 1;
					if (t === "PLAY_ON_DESKTOP") return 2;
					return 3;
				};
				queue.sort((a, b) => {
					const ia = normalizeQuest(a, null);
					const ib = normalizeQuest(b, null);
					return taskPriority(ia.taskName) - taskPriority(ib.taskName);
				});

				// Also auto-claim any already completed but unclaimed quests if enabled
				if (autoClaim && !Array.isArray(targetQuestIds)) {
					for (const q of rawQuests) {
						if (state.stopFlag) break;
						const info = normalizeQuest(q, null);
						if (info.completedAt && !info.claimedAt && !info.expired) {
							await claimQuestReward(info.id, info.questName, info.claimPlatform, false);
						}
					}
				}

				if (queue.length === 0) {
					state.running = false;
					emit("STATE", { running: false, activeQuestId: null, watchingActivityId: state.watchingActivityId });
					const pendingActivities = rawQuests
						.map(q => normalizeQuest(q, null))
						.filter(info => info.interactive && !info.completedAt && !info.expired
							&& enabledTasks.includes(info.taskName)
							&& (!Array.isArray(targetQuestIds) || targetQuestIds.length === 0 || targetQuestIds.includes(info.id)));
					if (pendingActivities.length > 0 && (autoLaunchActivities || (Array.isArray(targetQuestIds) && targetQuestIds.length > 0))) {
						log("QUEUE", "Launching interactive Activity quest(s) 1-by-1 (" + pendingActivities.length + " available)...");
						await state.launchActivityQuest(pendingActivities[0].id, pendingActivities.length > 1 || !Array.isArray(targetQuestIds), { autoEnroll, autoClaim });
					} else {
						log("IDLE", "No eligible uncompleted quests found.");
						await state.scan();
					}
					return;
				}

				log("QUEUE", "Found " + queue.length + " quest(s) to process.");

				while (queue.length > 0 && !state.stopFlag) {
					let quest = queue.shift();
					if (!quest) break;
					state.skipFlag = false;

					let info = normalizeQuest(quest, quest.id);
					state.activeQuestId = quest.id;
					emit("STATE", { running: true, activeQuestId: quest.id });
					emit("QUEST_PROGRESS", {
						questId: quest.id,
						secondsDone: info.secondsDone,
						secondsNeeded: info.secondsNeeded,
						state: "running"
					});

					if (!info.enrolledAt) {
						const enrolledRes = await ensureEnrolled(quest, mods, autoEnroll);
						if (!enrolledRes.enrolled) {
							if (!autoEnroll) {
								log("SKIP", "Skipping unenrolled quest (auto-enroll off): " + info.questName);
							}
							continue;
						}
						quest = enrolledRes.quest;
						info = enrolledRes.info;
					}

					const pid = Math.floor(Math.random() * 30000) + 1000;
					const taskName = info.taskName;
					const secondsNeeded = info.secondsNeeded;
					let secondsDone = info.secondsDone;
					const applicationId = info.applicationId;
					let questFinished = false;

					if (taskName === "WATCH_VIDEO" || taskName === "WATCH_VIDEO_ON_MOBILE") {
						const maxFuture = 10;
						const speed = 5;
						const enrolledAt = new Date(info.enrolledAt ?? Date.now()).getTime();
						let completed = false;
						const ticker = startLiveTicker(quest.id, secondsDone, secondsNeeded);

						log("WATCH", "Auto-completing video quest: " + info.questName + " (" + secondsNeeded + "s)");

						while (!state.stopFlag && !state.skipFlag) {
							if (secondsDone >= secondsNeeded) break;
							const maxAllowed = Math.floor((Date.now() - enrolledAt) / 1000) + maxFuture;
							const diff = maxAllowed - secondsDone;

							const step = Math.min(speed, Math.max(1, secondsNeeded - secondsDone));
							if (diff >= step) {
								const timestamp = Math.min(secondsNeeded, secondsDone + step);
								try {
									const res = await api.post({
										url: "/quests/" + quest.id + "/video-progress",
										body: { timestamp: Math.min(secondsNeeded, timestamp + Math.random()) }
									});
									completed = (res.body?.completed_at ?? res.body?.user_status?.completed_at) != null;
									const serverVal = res.body?.progress?.[taskName]?.value ?? res.body?.user_status?.progress?.[taskName]?.value;
									secondsDone = Math.min(
										secondsNeeded,
										typeof serverVal === "number" ? Math.max(serverVal, timestamp) : timestamp
									);
									ticker.sync(secondsDone);
									log("WATCH", info.questName + ": " + Math.floor(secondsDone) + "s / " + secondsNeeded + "s");
									emit("QUEST_PROGRESS", {
										questId: quest.id,
										secondsDone: Math.floor(secondsDone),
										secondsNeeded,
										state: completed ? "completed" : "running"
									});
									if (completed || secondsDone >= secondsNeeded) break;
								} catch (e) {
									if (e?.status === 429) {
										const waitSec = Number(e?.body?.retry_after || 5);
										log("WAIT", "Rate limited, pausing " + waitSec + "s...");
										await sleep(waitSec * 1000);
										continue;
									}
									log("ERROR", "Video progress failed for " + info.questName + ": " + (e?.message ?? e));
									break;
								}
							}

							await sleep(1000);
						}

						ticker.stop();

						if (!state.stopFlag && !state.skipFlag && !completed) {
							const waitNeeded = (enrolledAt + Math.max(0, secondsNeeded - maxFuture) * 1000) - Date.now();
							if (waitNeeded > 0 && waitNeeded < 15000) {
								await sleep(waitNeeded + 300);
							}
							if (!state.stopFlag && !state.skipFlag) {
								try {
									const finalRes = await api.post({
										url: "/quests/" + quest.id + "/video-progress",
										body: { timestamp: secondsNeeded }
									});
									const finalVal = finalRes.body?.progress?.[taskName]?.value ?? finalRes.body?.user_status?.progress?.[taskName]?.value ?? 0;
									completed = (finalRes.body?.completed_at ?? finalRes.body?.user_status?.completed_at) != null || finalVal >= secondsNeeded;
								} catch (e) {
									log("ERROR", "Final video tick failed for " + info.questName + ": " + (e?.message ?? e));
								}
							}
						}

						if (!state.stopFlag && !state.skipFlag && completed) {
							questFinished = true;
							log("DONE", "Completed: " + info.questName);
							emit("QUEST_DONE", { questId: quest.id, secondsDone: secondsNeeded, secondsNeeded });
						}

					} else if (taskName === "PLAY_ON_DESKTOP" && isApp && RunningGameStore) {
						try {
							if (!applicationId) {
								log("ERROR", "Missing applicationId for desktop quest: " + info.questName);
								continue;
							}
							let appData = null;
							try {
								const res = await Promise.race([
									api.get({ url: "/applications/public?application_ids=" + applicationId }),
									new Promise((_, rej) => setTimeout(() => rej(new Error("timeout")), 10000))
								]);
								appData = res?.body?.[0] ?? null;
							} catch (_) {}
							if (state.stopFlag || state.skipFlag) continue;
							const appName = appData?.name || info.applicationName || info.questName;
							const exeName = appData?.executables?.find(x => x.os === "win32")?.name?.replace(">", "")
								?? appName.replace(/[\\/\\\\:*?"<>|]/g, "") + ".exe";

							const ticker = startLiveTicker(quest.id, secondsDone, secondsNeeded, true);

							await new Promise((resolve) => {
								if (state.stopFlag || state.skipFlag) {
									ticker.stop();
									resolve();
									return;
								}

								const fakeGame = {
									cmdLine: "C:\\\\Program Files\\\\" + appName + "\\\\" + exeName,
									exeName,
									exePath: "c:/program files/" + appName.toLowerCase() + "/" + exeName,
									hidden: false,
									isLauncher: false,
									id: applicationId,
									name: appName,
									pid,
									pidPath: [pid],
									processName: appName,
									start: Date.now()
								};

								const origRgs = window.__QSTUDIO_ORIG__.getRunningGames || RunningGameStore.getRunningGames;
								const origForPid = window.__QSTUDIO_ORIG__.getGameForPID || RunningGameStore.getGameForPID;
								const rawReal = origRgs.call(RunningGameStore);
								const realGames = Array.isArray(rawReal) ? rawReal : [];
								const fakeGames = [fakeGame];
								let cleaned = false;
								let lastBeatAt = Date.now();
								let failStreak = 0;

								state.activeFakeGame = fakeGame;
								RunningGameStore.getRunningGames = () => fakeGames;
								RunningGameStore.getGameForPID = (p) => fakeGames.find(x => x.pid === p);
								FluxDispatcher.dispatch({ type: "RUNNING_GAMES_CHANGE", removed: realGames, added: [fakeGame], games: fakeGames });

								const cleanupGame = () => {
									if (cleaned) return;
									cleaned = true;
									clearInterval(hbWatchdog);
									ticker.stop();
									RunningGameStore.getRunningGames = origRgs;
									RunningGameStore.getGameForPID = origForPid;
									const rawCur = origRgs.call(RunningGameStore);
									const currentReal = Array.isArray(rawCur) ? rawCur : [];
									FluxDispatcher.dispatch({ type: "RUNNING_GAMES_CHANGE", removed: [fakeGame], added: currentReal, games: currentReal });
									state.activeFakeGame = null;
									FluxDispatcher.unsubscribe("QUESTS_SEND_HEARTBEAT_SUCCESS", onHeartbeat);
									FluxDispatcher.unsubscribe("QUESTS_SEND_HEARTBEAT_FAILURE", onHeartbeatFail);
									resolve();
								};

								const onHeartbeat = (data) => {
									if (state.stopFlag || state.skipFlag) {
										cleanupGame();
										return;
									}
									if (data.questId && data.questId !== quest.id) return;
									lastBeatAt = Date.now();
									failStreak = 0;
									const rawVal = data?.userStatus?.progress?.PLAY_ON_DESKTOP?.value
										?? data?.userStatus?.streamProgressSeconds
										?? QuestsStore?.getQuest?.(quest.id)?.userStatus?.progress?.PLAY_ON_DESKTOP?.value
										?? 0;
									const progress = Math.floor(Number(rawVal) || 0);
									const isDone = data?.userStatus?.completedAt != null || progress >= secondsNeeded;
									ticker.sync(progress);
									log("GAME", info.questName + ": " + progress + "s / " + secondsNeeded + "s");
									emit("QUEST_PROGRESS", {
										questId: quest.id,
										secondsDone: Math.min(secondsNeeded, isDone ? secondsNeeded : progress),
										secondsNeeded,
										state: isDone ? "completed" : "running"
									});
									if (isDone) {
										questFinished = true;
										log("DONE", "Completed: " + info.questName);
										emit("QUEST_DONE", { questId: quest.id, secondsDone: secondsNeeded, secondsNeeded });
										cleanupGame();
									}
								};

								const onHeartbeatFail = (data) => {
									if (data?.questId && data.questId !== quest.id) return;
									failStreak += 1;
									log("WARN", "Heartbeat failed for " + info.questName + " (attempt " + failStreak + "); keeping simulation active...");
									if (failStreak >= 5) {
										log("ERROR", "Too many consecutive heartbeat failures for " + info.questName + "; moving on.");
										cleanupGame();
									}
								};

								const hbWatchdog = setInterval(() => {
									if (cleaned || state.stopFlag || state.skipFlag) {
										cleanupGame();
										return;
									}
									const latestQ = QuestsStore?.getQuest?.(quest.id);
									if (latestQ?.userStatus?.completedAt != null) {
										questFinished = true;
										log("DONE", "Completed: " + info.questName);
										emit("QUEST_DONE", { questId: quest.id, secondsDone: secondsNeeded, secondsNeeded });
										cleanupGame();
										return;
									}
									if (Date.now() - lastBeatAt > 75000) {
										lastBeatAt = Date.now();
										RunningGameStore.getRunningGames = () => fakeGames;
										RunningGameStore.getGameForPID = (p) => fakeGames.find(x => x.pid === p);
										FluxDispatcher.dispatch({ type: "RUNNING_GAMES_CHANGE", removed: [], added: [fakeGame], games: fakeGames });
										log("GAME", "Re-syncing game heartbeat for " + info.questName + "...");
									}
								}, 15000);

								state.cleanups.push(cleanupGame);
								FluxDispatcher.subscribe("QUESTS_SEND_HEARTBEAT_SUCCESS", onHeartbeat);
								FluxDispatcher.subscribe("QUESTS_SEND_HEARTBEAT_FAILURE", onHeartbeatFail);
								log("GAME", "Simulating " + appName + " for " + info.questName + "...");
							});
						} catch (e) {
							log("ERROR", "PLAY_ON_DESKTOP failed for " + info.questName + ": " + (e?.message ?? e));
						}

					} else if (taskName === "STREAM_ON_DESKTOP" && isApp && ApplicationStreamingStore) {
						const ticker = startLiveTicker(quest.id, secondsDone, secondsNeeded, true);

						await new Promise((resolve) => {
							if (state.stopFlag || state.skipFlag) {
								ticker.stop();
								resolve();
								return;
							}

							const origStream = window.__QSTUDIO_ORIG__.getStreamerActiveStreamMetadata || ApplicationStreamingStore.getStreamerActiveStreamMetadata;
							let cleaned = false;
							let lastBeatAt = Date.now();
							ApplicationStreamingStore.getStreamerActiveStreamMetadata = () => ({ id: applicationId, pid, sourceName: null });

							const cleanupStream = () => {
								if (cleaned) return;
								cleaned = true;
								clearInterval(streamWatchdog);
								ticker.stop();
								ApplicationStreamingStore.getStreamerActiveStreamMetadata = origStream;
								FluxDispatcher.unsubscribe("QUESTS_SEND_HEARTBEAT_SUCCESS", onHeartbeat);
								resolve();
							};

							const onHeartbeat = (data) => {
								if (state.stopFlag || state.skipFlag) {
									cleanupStream();
									return;
								}
								if (data.questId && data.questId !== quest.id) return;
								lastBeatAt = Date.now();
								const rawVal = data?.userStatus?.progress?.STREAM_ON_DESKTOP?.value
									?? data?.userStatus?.streamProgressSeconds
									?? QuestsStore?.getQuest?.(quest.id)?.userStatus?.progress?.STREAM_ON_DESKTOP?.value
									?? 0;
								const progress = Math.floor(Number(rawVal) || 0);
								const isDone = data?.userStatus?.completedAt != null || progress >= secondsNeeded;
								ticker.sync(progress);
								log("STREAM", info.questName + ": " + progress + "s / " + secondsNeeded + "s");
								emit("QUEST_PROGRESS", {
									questId: quest.id,
									secondsDone: Math.min(secondsNeeded, isDone ? secondsNeeded : progress),
									secondsNeeded,
									state: isDone ? "completed" : "running"
								});
								if (isDone) {
									questFinished = true;
									log("DONE", "Completed: " + info.questName);
									emit("QUEST_DONE", { questId: quest.id, secondsDone: secondsNeeded, secondsNeeded });
									cleanupStream();
								}
							};

							const streamWatchdog = setInterval(() => {
								if (cleaned || state.stopFlag || state.skipFlag) {
									cleanupStream();
									return;
								}
								const latestQ = QuestsStore?.getQuest?.(quest.id);
								if (latestQ?.userStatus?.completedAt != null) {
									questFinished = true;
									log("DONE", "Completed: " + info.questName);
									emit("QUEST_DONE", { questId: quest.id, secondsDone: secondsNeeded, secondsNeeded });
									cleanupStream();
									return;
								}
								if (Date.now() - lastBeatAt > 75000) {
									lastBeatAt = Date.now();
									log("STREAM", "Waiting for stream heartbeat (make sure you are streaming any window in VC with 1+ other person).");
								}
							}, 15000);

							state.cleanups.push(cleanupStream);
							FluxDispatcher.subscribe("QUESTS_SEND_HEARTBEAT_SUCCESS", onHeartbeat);
							log("STREAM", "Spoofing stream for " + info.questName + " (stream any window in VC with 1+ person).");
						});

					} else if (taskName === "PLAY_ACTIVITY" && ChannelStore && GuildChannelStore) {
						const privateChannelId = ChannelStore.getSortedPrivateChannels?.()[0]?.id;
						const guildWithVoice = Object.values(GuildChannelStore.getAllGuilds?.() ?? {}).find(x => x != null && x.VOCAL?.length > 0);
						const channelId = privateChannelId ?? guildWithVoice?.VOCAL?.[0]?.channel?.id;

						if (!channelId) {
							log("ERROR", "No private or voice channel found for " + info.questName);
							continue;
						}

						const streamKey = "call:" + channelId + ":1";
						const ticker = startLiveTicker(quest.id, secondsDone, secondsNeeded);
						let actErrors = 0;

						while (!state.stopFlag && !state.skipFlag) {
							try {
								const hbBody = { stream_key: streamKey, terminal: false };
								if (applicationId) hbBody.application_id = applicationId;
								const res = await api.post({
									url: "/quests/" + quest.id + "/heartbeat",
									body: hbBody
								});
								actErrors = 0;
								const rawAct = res.body?.progress?.PLAY_ACTIVITY?.value ?? res.body?.user_status?.progress?.PLAY_ACTIVITY?.value ?? 0;
								const progress = Math.floor(Number(rawAct) || 0);
								const isDone = (res.body?.completed_at ?? res.body?.user_status?.completed_at) != null || progress >= secondsNeeded;
								ticker.sync(progress);
								log("ACTIVITY", info.questName + ": " + progress + "s / " + secondsNeeded + "s");
								emit("QUEST_PROGRESS", {
									questId: quest.id,
									secondsDone: Math.min(secondsNeeded, isDone ? secondsNeeded : progress),
									secondsNeeded,
									state: isDone ? "completed" : "running"
								});
								if (isDone) {
									const termBody = { stream_key: streamKey, terminal: true };
									if (applicationId) termBody.application_id = applicationId;
									await api.post({
										url: "/quests/" + quest.id + "/heartbeat",
										body: termBody
									});
									questFinished = true;
									log("DONE", "Completed: " + info.questName);
									emit("QUEST_DONE", { questId: quest.id, secondsDone: secondsNeeded, secondsNeeded });
									break;
								}
							} catch (e) {
								if (e?.status === 429) {
									const waitSec = Math.max(5, Number(e?.body?.retry_after || 10));
									log("WAIT", "Activity rate-limited, pausing " + waitSec + "s...");
									await sleep(waitSec * 1000);
									continue;
								}
								actErrors += 1;
								log("WARN", "Activity heartbeat error (" + actErrors + "): " + (e?.message ?? e));
								if (actErrors >= 3) {
									log("ERROR", "Activity heartbeat failed repeatedly for " + info.questName);
									break;
								}
							}
							await sleep(20000);
						}

						ticker.stop();
					} else {
						log("SKIP", "Unsupported or unavailable module for: " + info.questName + " (" + taskName + ")");
					}

					if (questFinished && autoClaim && !state.stopFlag && !state.skipFlag) {
						await claimQuestReward(quest.id, info.questName, info.claimPlatform, true, false, true);
					}
				}

				if (state.watchdogTimer) {
					clearInterval(state.watchdogTimer);
					state.watchdogTimer = null;
				}
				const stoppedManually = state.stopFlag;
				state.running = false;
				state.activeQuestId = null;
				if (stoppedManually) {
					log("STOPPED", "Quest runner stopped cleanly.");
				} else {
					log("ALL_DONE", "All queued auto-quests finished!");
				}
				emit("STATE", { running: false, activeQuestId: null, watchingActivityId: state.watchingActivityId });
				await state.scan();

				if (!stoppedManually && autoLaunchActivities && !Array.isArray(targetQuestIds) && enabledTasks.includes("ACHIEVEMENT_IN_ACTIVITY")) {
					const latestAll = await readRawQuests(mods);
					const nextActs = latestAll
						.map(q => normalizeQuest(q, null))
						.filter(info => info.interactive && !info.completedAt && !info.expired);
					if (nextActs.length > 0) {
						log("QUEUE", "Starting 1-by-1 interactive Activity quests (" + nextActs.length + " remaining)...");
						await state.launchActivityQuest(nextActs[0].id, true, { autoEnroll, autoClaim });
					}
				}
			} catch (fatalErr) {
				if (state.watchdogTimer) {
					clearInterval(state.watchdogTimer);
					state.watchdogTimer = null;
				}
				runAllCleanups();
				restoreOriginalStores();
				state.running = false;
				state.activeQuestId = null;
				log("ERROR", "Quest runner failed: " + (fatalErr?.message ?? fatalErr));
				emit("STATE", { running: false, activeQuestId: null });
			}
		})();

		return "STARTED";
	};

	return "INITIALIZED";
})();
