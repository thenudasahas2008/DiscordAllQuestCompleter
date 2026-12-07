using System;
using System.Collections.Generic;
using System.IO;
using System.Net.WebSockets;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;

namespace DiscordQuestStudio
{
	public class CdpClient : IDisposable
	{
		private const string BridgePrefix = "__QSTUDIO__";
		private ClientWebSocket _ws;
		private CancellationTokenSource _cts;
		private int _nextId = 10;
		private readonly SemaphoreSlim _sendLock = new SemaphoreSlim(1, 1);
		private readonly JavaScriptSerializer _json = new JavaScriptSerializer { MaxJsonLength = 10485760 };
		private int _disconnectedRaised;

		public event Action<string, Dictionary<string, object>> OnBridgeEvent;
		public event Action<int> OnEvalCompleted;
		public event Action OnDisconnected;

		public bool IsOpen
		{
			get { return _ws != null && _ws.State == WebSocketState.Open; }
		}

		private void RaiseDisconnectedOnce()
		{
			if (Interlocked.Exchange(ref _disconnectedRaised, 1) == 0 && OnDisconnected != null)
			{
				try { OnDisconnected(); } catch { }
			}
		}

		public async Task ConnectAsync(string wsUrl)
		{
			Dispose();
			Interlocked.Exchange(ref _disconnectedRaised, 0);
			_cts = new CancellationTokenSource();
			_ws = new ClientWebSocket();
			_ws.Options.KeepAliveInterval = TimeSpan.FromSeconds(15);
			using (var connectTimeout = new CancellationTokenSource(8000))
			using (var linked = CancellationTokenSource.CreateLinkedTokenSource(_cts.Token, connectTimeout.Token))
			{
				await _ws.ConnectAsync(new Uri(wsUrl), linked.Token).ConfigureAwait(false);
			}
			var unusedReceive = Task.Run(() => ReceiveLoopAsync(_cts.Token));
			await SendRawAsync(1, "Runtime.enable", new Dictionary<string, object>()).ConfigureAwait(false);
			await SendRawAsync(9, "Runtime.addBinding", new Dictionary<string, object> { { "name", "__qstudioEmit" } }).ConfigureAwait(false);
		}

		public async Task<int> EvaluateAsync(string expression, bool awaitPromise = false, int? customId = null)
		{
			var paramsDict = new Dictionary<string, object>
			{
				{ "expression", expression },
				{ "returnByValue", true },
				{ "awaitPromise", awaitPromise }
			};
			int id = customId ?? Interlocked.Increment(ref _nextId);
			await SendRawAsync(id, "Runtime.evaluate", paramsDict).ConfigureAwait(false);
			return id;
		}

		private async Task SendRawAsync(int id, string method, Dictionary<string, object> paramObj)
		{
			var ws = _ws;
			var cts = _cts;
			if (ws == null || ws.State != WebSocketState.Open || cts == null || cts.IsCancellationRequested) return;

			var msg = new Dictionary<string, object>
			{
				{ "id", id },
				{ "method", method },
				{ "params", paramObj }
			};
			string text = _json.Serialize(msg);
			byte[] bytes = Encoding.UTF8.GetBytes(text);

			bool locked = false;
			try
			{
				locked = await _sendLock.WaitAsync(3000, cts.Token).ConfigureAwait(false);
				if (!locked) return;

				ws = _ws;
				if (ws != null && ws.State == WebSocketState.Open && !cts.IsCancellationRequested)
				{
					using (var sendTimeout = new CancellationTokenSource(4000))
					using (var linked = CancellationTokenSource.CreateLinkedTokenSource(cts.Token, sendTimeout.Token))
					{
						await ws.SendAsync(new ArraySegment<byte>(bytes), WebSocketMessageType.Text, true, linked.Token).ConfigureAwait(false);
					}
				}
			}
			catch
			{
				if (cts != null && !cts.IsCancellationRequested)
				{
					RaiseDisconnectedOnce();
				}
			}
			finally
			{
				if (locked)
				{
					try { _sendLock.Release(); } catch { }
				}
			}
		}

		private async Task ReceiveLoopAsync(CancellationToken token)
		{
			var buffer = new byte[16384];
			try
			{
				while (_ws != null && _ws.State == WebSocketState.Open && !token.IsCancellationRequested)
				{
					using (var ms = new MemoryStream())
					{
						WebSocketReceiveResult result;
						do
						{
							result = await _ws.ReceiveAsync(new ArraySegment<byte>(buffer), token).ConfigureAwait(false);
							if (result.MessageType == WebSocketMessageType.Close)
							{
								RaiseDisconnectedOnce();
								return;
							}
							ms.Write(buffer, 0, result.Count);
						}
						while (!result.EndOfMessage);

						string raw = Encoding.UTF8.GetString(ms.ToArray());
						ProcessMessage(raw);
					}
				}
			}
			catch
			{
				if (!token.IsCancellationRequested)
				{
					RaiseDisconnectedOnce();
				}
			}
		}

		private void EmitJsonPayload(string jsonStr)
		{
			if (string.IsNullOrEmpty(jsonStr)) return;
			try
			{
				var evt = _json.Deserialize<Dictionary<string, object>>(jsonStr);
				if (evt != null)
				{
					object typeObj, payloadObj;
					evt.TryGetValue("type", out typeObj);
					evt.TryGetValue("payload", out payloadObj);
					var evtType = typeObj as string ?? "";
					var payload = payloadObj as Dictionary<string, object> ?? new Dictionary<string, object>();
					if (OnBridgeEvent != null) OnBridgeEvent(evtType, payload);
				}
			}
			catch { }
		}

		private void ProcessMessage(string raw)
		{
			if (string.IsNullOrEmpty(raw)) return;
			// Fast pre-filter: discard noisy Discord console logs before JSON allocation
			bool maybeBridge = raw.IndexOf("__QSTUDIO__", StringComparison.Ordinal) >= 0
				|| raw.IndexOf("\"__qstudioEmit\"", StringComparison.Ordinal) >= 0;
			bool maybeReply = raw.IndexOf("\"id\":", StringComparison.Ordinal) >= 0;
			if (!maybeBridge && !maybeReply) return;

			Dictionary<string, object> msg;
			try
			{
				msg = _json.Deserialize<Dictionary<string, object>>(raw);
			}
			catch
			{
				return;
			}
			if (msg == null) return;

			object methodObj;
			var methodName = msg.TryGetValue("method", out methodObj) ? methodObj as string : null;
			if (methodName == "Runtime.bindingCalled")
			{
				object paramsObj;
				if (msg.TryGetValue("params", out paramsObj) && paramsObj is Dictionary<string, object>)
				{
					var p = (Dictionary<string, object>)paramsObj;
					object nameObj, payloadObj;
					if (p.TryGetValue("name", out nameObj) && (nameObj as string) == "__qstudioEmit" && p.TryGetValue("payload", out payloadObj))
					{
						EmitJsonPayload(payloadObj as string);
					}
				}
				return;
			}

			if (methodName == "Runtime.consoleAPICalled")
			{
				object paramsObj;
				if (msg.TryGetValue("params", out paramsObj) && paramsObj is Dictionary<string, object>)
				{
					var p = (Dictionary<string, object>)paramsObj;
					object argsObj;
					if (p.TryGetValue("args", out argsObj) && argsObj is System.Collections.IEnumerable && !(argsObj is string))
					{
						var sb = new StringBuilder();
						foreach (var a in (System.Collections.IEnumerable)argsObj)
						{
							var arg = a as Dictionary<string, object>;
							if (arg == null) continue;
							object val;
							if (arg.TryGetValue("value", out val) && val != null) sb.Append(val.ToString());
							else if (arg.TryGetValue("description", out val) && val != null) sb.Append(val.ToString());
							sb.Append(" ");
						}
						string text = sb.ToString().TrimEnd();
						if (text.StartsWith(BridgePrefix, StringComparison.Ordinal))
						{
							EmitJsonPayload(text.Substring(BridgePrefix.Length));
						}
					}
				}
				return;
			}

			object idObj;
			if (msg.TryGetValue("id", out idObj) && idObj != null)
			{
				int id;
				if (int.TryParse(idObj.ToString(), out id) && OnEvalCompleted != null)
				{
					OnEvalCompleted(id);
				}
			}
		}

		public void Dispose()
		{
			Interlocked.Exchange(ref _disconnectedRaised, 1);
			try { if (_cts != null) _cts.Cancel(); } catch { }
			try { if (_ws != null) _ws.Dispose(); } catch { }
			_ws = null;
		}
	}
}
