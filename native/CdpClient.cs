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

		public event Action<string, Dictionary<string, object>> OnBridgeEvent;
		public event Action<int> OnEvalCompleted;
		public event Action OnDisconnected;

		public bool IsOpen
		{
			get { return _ws != null && _ws.State == WebSocketState.Open; }
		}

		public async Task ConnectAsync(string wsUrl)
		{
			Dispose();
			_cts = new CancellationTokenSource();
			_ws = new ClientWebSocket();
			await _ws.ConnectAsync(new Uri(wsUrl), _cts.Token).ConfigureAwait(false);
			var unusedReceive = Task.Run(() => ReceiveLoopAsync(_cts.Token));
			await SendRawAsync(1, "Runtime.enable", new Dictionary<string, object>()).ConfigureAwait(false);
		}

		public Task<int> EvaluateAsync(string expression, bool awaitPromise = false, int? customId = null)
		{
			var paramsDict = new Dictionary<string, object>
			{
				{ "expression", expression },
				{ "returnByValue", true },
				{ "awaitPromise", awaitPromise }
			};
			int id = customId ?? Interlocked.Increment(ref _nextId);
			return SendRawAsync(id, "Runtime.evaluate", paramsDict).ContinueWith(_ => id);
		}

		private async Task SendRawAsync(int id, string method, Dictionary<string, object> paramObj)
		{
			if (!IsOpen) return;
			var msg = new Dictionary<string, object>
			{
				{ "id", id },
				{ "method", method },
				{ "params", paramObj }
			};
			string text = _json.Serialize(msg);
			byte[] bytes = Encoding.UTF8.GetBytes(text);
			await _sendLock.WaitAsync().ConfigureAwait(false);
			try
			{
				if (IsOpen)
				{
					await _ws.SendAsync(new ArraySegment<byte>(bytes), WebSocketMessageType.Text, true, _cts.Token).ConfigureAwait(false);
				}
			}
			finally
			{
				_sendLock.Release();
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
								if (OnDisconnected != null) OnDisconnected();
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
				if (!token.IsCancellationRequested && OnDisconnected != null)
				{
					OnDisconnected();
				}
			}
		}

		private void ProcessMessage(string raw)
		{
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
			if (msg.TryGetValue("method", out methodObj) && (methodObj as string) == "Runtime.consoleAPICalled")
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
							try
							{
								var evt = _json.Deserialize<Dictionary<string, object>>(text.Substring(BridgePrefix.Length));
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
			try { if (_cts != null) _cts.Cancel(); } catch { }
			try { if (_ws != null) _ws.Dispose(); } catch { }
			_ws = null;
		}
	}
}
