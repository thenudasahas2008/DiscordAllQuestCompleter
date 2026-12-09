using System;
using System.Collections;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using System.Windows.Shell;
using System.Windows.Threading;

namespace DiscordQuestStudio
{
	public class QuestCardVisual
	{
		public Border CardBorder { get; set; }
		public Border StatePill { get; set; }
		public TextBlock StateText { get; set; }
		public TextBlock TimeLeftText { get; set; }
		public TextBlock RemainingBadge { get; set; }
		public TextBlock PercentText { get; set; }
		public ProgressBar Bar { get; set; }
		public Button ActionBtn { get; set; }
		public TextBlock StatusFootText { get; set; }
		public string LastAppliedState { get; set; }
		public bool LastAppliedRunning { get; set; }
		public Brush RestBorderBrush { get; set; }
	}

	public class ThemePalette
	{
		public string Id { get; set; }
		public string Name { get; set; }
		public Color BgRoot { get; set; }
		public Color BgSidebar { get; set; }
		public Color BgPanel { get; set; }
		public Color BgCard { get; set; }
		public Color Border { get; set; }
		public Color Accent { get; set; }
		public Color Accent2 { get; set; }
	}

	public class StudioWindow : Window
	{
		private const string AppVersion = "3.11.3";
		private const string GitHubRepoUrl = "https://github.com/thenudasahas2008/DiscordAllQuestCompleter";
		private const string GitHubLatestReleaseApi = "https://api.github.com/repos/thenudasahas2008/DiscordAllQuestCompleter/releases/latest";
		private const string GitHubReleasesPageUrl = GitHubRepoUrl + "/releases/latest";
		private const string GitHubReleasesAtomUrl = GitHubRepoUrl + "/releases.atom";
		private static readonly HttpClient UpdateHttp = CreateUpdateHttpClient(true);
		private static readonly HttpClient UpdateNoRedirectHttp = CreateUpdateHttpClient(false);
		private static readonly Color TextPrimary = Color.FromRgb(241, 245, 255);
		private static readonly Color TextMuted = Color.FromRgb(138, 150, 178);
		private static readonly Color AccentGreen = Color.FromRgb(34, 197, 94);
		private static readonly Color AccentCyan = Color.FromRgb(56, 189, 248);
		private static readonly Color AccentAmber = Color.FromRgb(245, 158, 11);
		private static readonly Color AccentRed = Color.FromRgb(239, 68, 68);
		private static readonly Color AccentPurple = Color.FromRgb(168, 85, 247);

		private Color BgRoot = Color.FromRgb(10, 7, 17);
		private Color BgSidebar = Color.FromRgb(15, 11, 28);
		private Color BgPanel = Color.FromRgb(22, 16, 40);
		private Color BgCard = Color.FromRgb(29, 22, 52);
		private Color BorderSubtle = Color.FromRgb(49, 38, 84);
		private Color AccentBlurple = Color.FromRgb(139, 92, 246);
		private Color AccentSecondary = Color.FromRgb(236, 72, 153);

		private static readonly ThemePalette[] Themes = new[]
		{
			new ThemePalette { Id = "violet", Name = "Midnight Violet", BgRoot = Color.FromRgb(10, 7, 17), BgSidebar = Color.FromRgb(15, 11, 28), BgPanel = Color.FromRgb(22, 16, 40), BgCard = Color.FromRgb(29, 22, 52), Border = Color.FromRgb(49, 38, 84), Accent = Color.FromRgb(139, 92, 246), Accent2 = Color.FromRgb(236, 72, 153) },
			new ThemePalette { Id = "obsidian", Name = "Obsidian", BgRoot = Color.FromRgb(9, 11, 17), BgSidebar = Color.FromRgb(13, 16, 26), BgPanel = Color.FromRgb(19, 24, 38), BgCard = Color.FromRgb(24, 31, 48), Border = Color.FromRgb(39, 49, 75), Accent = Color.FromRgb(88, 101, 242), Accent2 = Color.FromRgb(56, 189, 248) },
			new ThemePalette { Id = "emerald", Name = "Emerald Carbon", BgRoot = Color.FromRgb(6, 12, 10), BgSidebar = Color.FromRgb(10, 19, 16), BgPanel = Color.FromRgb(15, 28, 24), BgCard = Color.FromRgb(20, 38, 32), Border = Color.FromRgb(33, 61, 51), Accent = Color.FromRgb(16, 185, 129), Accent2 = Color.FromRgb(45, 212, 191) },
			new ThemePalette { Id = "arctic", Name = "Arctic Frost", BgRoot = Color.FromRgb(9, 14, 22), BgSidebar = Color.FromRgb(14, 21, 32), BgPanel = Color.FromRgb(20, 30, 45), BgCard = Color.FromRgb(27, 40, 60), Border = Color.FromRgb(44, 63, 92), Accent = Color.FromRgb(59, 130, 246), Accent2 = Color.FromRgb(56, 189, 248) }
		};
		private int _themeIndex = 0;

		[DllImport("dwmapi.dll", PreserveSig = true)]
		private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int attrValue, int attrSize);

		private readonly CdpClient _cdp = new CdpClient();
		private readonly JavaScriptSerializer _json = new JavaScriptSerializer { MaxJsonLength = 10485760 };
		private readonly string _payloadScript;
		private readonly RunnerOptions _options = new RunnerOptions();
		private readonly List<QuestItem> _quests = new List<QuestItem>();
		private readonly Dictionary<string, string> _moduleStatus = new Dictionary<string, string>();
		private readonly Dictionary<string, QuestCardVisual> _questCards = new Dictionary<string, QuestCardVisual>();
		private readonly Dictionary<string, Border> _moduleBadges = new Dictionary<string, Border>();
		private readonly Dictionary<string, TextBlock> _moduleBadgeTexts = new Dictionary<string, TextBlock>();
		private readonly Dictionary<string, Brush> _brushCache = new Dictionary<string, Brush>();

		private bool _isRunning;
		private bool _isConnecting;
		private bool _isShuttingDown;
		private bool _autoStartAttempted;
		private bool _notReadyRetryPending;
		private int? _debugPort;
		private string _channelName = "Detecting Discord...";
		private string _connectionState = "connecting";
		private int _logCount;
		private string _activeFilter = "active";
		private string _searchQuery = "";
		private string _activeQuestId;
		private string _watchingActivityId;
		private string _currentView = "dashboard";
		private string _latestReleaseTag;
		private string _latestDownloadUrl;
		private string _latestReleaseHtmlUrl = GitHubReleasesPageUrl;
		private string _promptedUpdateTag;
		private Window _activeUpdateModal;
		private TaskCompletionSource<bool> _stopAckTcs;
		private CancellationTokenSource _keepaliveCts;

		// UI Elements
		private TextBlock _connLabel, _connMsg, _channelInfo, _viewTitle;
		private Border _connBadge, _toastBanner, _heroBanner;
		private TextBlock _toastText, _heroTitle, _heroMeta, _heroCountdown, _heroQueueEta, _heroPercent, _updateStatusText;
		private ProgressBar _heroBar;
		private Ellipse _connDot;
		private TextBlock _navEligibleBadge, _navHealthBadge, _navSettingsBadge, _navLogBadge;
		private TextBlock _kpiEligible, _kpiDone, _kpiHealth, _kpiState, _kpiStateSub;
		private Button _btnStartAll, _btnStopAll, _btnScan, _btnDiagnose, _btnCheckUpdates, _btnInstallUpdate, _btnOpenRelease;
		private Border _outerFrame, _sidebarBorder, _topbarBorder, _connCardBorder, _logoBorder;
		private System.Windows.Shapes.Path _logoCoreMark;
		private readonly Dictionary<string, Button> _themeButtons = new Dictionary<string, Button>();
		private readonly Dictionary<string, Button> _navButtons = new Dictionary<string, Button>();
		private readonly Dictionary<string, Button> _filterButtons = new Dictionary<string, Button>();
		private readonly Dictionary<string, UIElement> _views = new Dictionary<string, UIElement>();
		private UniformGrid _questsGrid;
		private TextBlock _emptyQuestsText;
		private Border _emptyQuestsBox;
		private StackPanel _logsStack;
		private ScrollViewer _logsScroll, _dashboardScroll;

		public StudioWindow(bool isSmokeTest)
		{
			_payloadScript = LoadEmbeddedPayload();
			LoadSettings();

			Title = "Discord Quest Studio";
			Width = 940;
			Height = 630;
			MinWidth = 760;
			MinHeight = 480;
			WindowStartupLocation = WindowStartupLocation.CenterScreen;
			Background = new SolidColorBrush(BgRoot);
			Foreground = new SolidColorBrush(TextPrimary);
			FontFamily = new FontFamily("Segoe UI");
			UseLayoutRounding = true;
			SnapsToDevicePixels = true;
			TextOptions.SetTextFormattingMode(this, TextFormattingMode.Display);

			Resources.Add(typeof(ScrollBar), CreateDarkScrollBarStyle());
			UpdateThemeResources();

			var chrome = new WindowChrome
			{
				CaptionHeight = 46,
				CornerRadius = new CornerRadius(12),
				GlassFrameThickness = new Thickness(0),
				ResizeBorderThickness = new Thickness(6),
				UseAeroCaptionButtons = false
			};
			WindowChrome.SetWindowChrome(this, chrome);

			SourceInitialized += (s, e) => EnableDarkTitleBar();
			SizeChanged += (s, e) => UpdateResponsiveColumns();
			Closing += OnWindowClosing;

			BuildLayout();
			WireCdpEvents();

			if (!isSmokeTest)
			{
				try { Icon = CreateBrandWindowIcon(); } catch { }
			}

			if (isSmokeTest)
			{
				ShowInTaskbar = false;
				Opacity = 0;
				Loaded += (s, e) =>
				{
					bool ok = !string.IsNullOrEmpty(_payloadScript) && _questsGrid != null;
					Environment.Exit(ok ? 0 : 1);
				};
			}
			else
			{
				Loaded += async (s, e) =>
				{
					try
					{
						AppendLog("UI", "Discord Quest Studio v" + AppVersion + " ready.");
						StartKeepaliveLoop();
						var unusedUpdateCheck = CheckForUpdatesAsync(true);
						await ConnectDiscordAsync();
					}
					catch (Exception ex)
					{
						AppendLog("ERROR", "Startup error: " + ex.Message);
					}
				};
			}
		}

		private void UpdateResponsiveColumns()
		{
			if (_questsGrid == null) return;
			_questsGrid.Columns = ActualWidth >= 880 ? 2 : 1;
		}

		private void EnableDarkTitleBar()
		{
			try
			{
				var hwnd = new WindowInteropHelper(this).Handle;
				int useDark = 1;
				DwmSetWindowAttribute(hwnd, 20, ref useDark, Marshal.SizeOf(typeof(int)));
				DwmSetWindowAttribute(hwnd, 19, ref useDark, Marshal.SizeOf(typeof(int)));
			}
			catch { }
		}

		private static string LoadEmbeddedPayload()
		{
			var asm = Assembly.GetExecutingAssembly();
			using (var stream = asm.GetManifestResourceStream("payload.js"))
			{
				if (stream == null) throw new Exception("Embedded payload.js resource missing.");
				using (var reader = new StreamReader(stream, Encoding.UTF8))
				{
					return reader.ReadToEnd();
				}
			}
		}

		private static System.Windows.Shapes.Path MakeIcon(string pathData, Color color, double size = 14)
		{
			return new System.Windows.Shapes.Path
			{
				Data = Geometry.Parse(pathData),
				Fill = new SolidColorBrush(color),
				Width = size,
				Height = size,
				Stretch = Stretch.Uniform,
				VerticalAlignment = VerticalAlignment.Center
			};
		}

		private static Style CreateDarkScrollBarStyle()
		{
			const string xaml = @"
<Style xmlns='http://schemas.microsoft.com/winfx/2006/xaml/presentation' TargetType='ScrollBar'>
  <Setter Property='Width' Value='7'/>
  <Setter Property='MinWidth' Value='7'/>
  <Setter Property='Background' Value='Transparent'/>
  <Setter Property='Template'>
    <Setter.Value>
      <ControlTemplate TargetType='ScrollBar'>
        <Track Name='PART_Track' IsDirectionReversed='True'>
          <Track.Thumb>
            <Thumb>
              <Thumb.Template>
                <ControlTemplate TargetType='Thumb'>
                  <Border Background='#2C3652' CornerRadius='3.5'/>
                </ControlTemplate>
              </Thumb.Template>
            </Thumb>
          </Track.Thumb>
        </Track>
      </ControlTemplate>
    </Setter.Value>
  </Setter>
</Style>";
			return (Style)System.Windows.Markup.XamlReader.Parse(xaml);
		}

		private void BuildLayout()
		{
			var outerFrame = new Border
			{
				BorderThickness = new Thickness(1)
			};
			outerFrame.SetResourceReference(Border.BackgroundProperty, "BrushBgRoot");
			outerFrame.SetResourceReference(Border.BorderBrushProperty, "BrushBorder");
			_outerFrame = outerFrame;

			var root = new Grid();
			root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(234) });
			root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

			// Sidebar
			var sidebar = new Border
			{
				BorderThickness = new Thickness(0),
				Padding = new Thickness(14)
			};
			sidebar.SetResourceReference(Border.BackgroundProperty, "BrushBgSidebar");
			_sidebarBorder = sidebar;
			var sideGrid = new Grid();
			sideGrid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
			sideGrid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
			sideGrid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
			sideGrid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

			// Brand Header
			var brandPanel = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(2, 4, 2, 16) };
			var logoBorder = BuildStudioLogo(38, 11, true);
			logoBorder.Margin = new Thickness(0, 0, 10, 0);
			_logoBorder = logoBorder;
			var brandTextStack = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
			brandTextStack.Children.Add(new TextBlock { Text = "Quest Studio", FontSize = 15, FontWeight = FontWeights.Bold, Foreground = new SolidColorBrush(TextPrimary) });
			brandTextStack.Children.Add(new TextBlock { Text = "v" + AppVersion + " • Self-Healing", FontSize = 10.5, Foreground = new SolidColorBrush(TextMuted) });
			brandPanel.Children.Add(logoBorder);
			brandPanel.Children.Add(brandTextStack);
			Grid.SetRow(brandPanel, 0);
			sideGrid.Children.Add(brandPanel);

			// Connection Card (clean soft-rounded badge, zero squished oval!)
			var connCard = new Border
			{
				BorderThickness = new Thickness(1),
				CornerRadius = new CornerRadius(10),
				Padding = new Thickness(11),
				Margin = new Thickness(0, 0, 0, 14)
			};
			connCard.SetResourceReference(Border.BackgroundProperty, "BrushBgPanel");
			connCard.SetResourceReference(Border.BorderBrushProperty, "BrushBorder");
			_connCardBorder = connCard;
			var connStack = new StackPanel();
			var connTop = new Grid();
			connTop.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
			connTop.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

			_connBadge = new Border
			{
				CornerRadius = new CornerRadius(6),
				Padding = new Thickness(8, 4, 9, 4),
				HorizontalAlignment = HorizontalAlignment.Left,
				Background = new SolidColorBrush(Color.FromArgb(30, 56, 189, 248))
			};
			var badgeInner = new StackPanel { Orientation = Orientation.Horizontal };
			_connDot = new Ellipse { Width = 7, Height = 7, Fill = new SolidColorBrush(AccentCyan), Margin = new Thickness(0, 0, 6, 0), VerticalAlignment = VerticalAlignment.Center };
			_connLabel = new TextBlock { Text = "Connecting", FontSize = 11.5, FontWeight = FontWeights.SemiBold, Foreground = new SolidColorBrush(AccentCyan), VerticalAlignment = VerticalAlignment.Center };
			badgeInner.Children.Add(_connDot);
			badgeInner.Children.Add(_connLabel);
			_connBadge.Child = badgeInner;
			connTop.Children.Add(_connBadge);

			var btnReconnect = MakeButton("↻", BgCard, TextPrimary, 26, 25);
			btnReconnect.Padding = new Thickness(4, 1, 4, 1);
			btnReconnect.ToolTip = "Reconnect Discord";
			btnReconnect.Click += async (s, e) => await ConnectDiscordAsync();
			Grid.SetColumn(btnReconnect, 1);
			connTop.Children.Add(btnReconnect);

			connStack.Children.Add(connTop);
			_channelInfo = new TextBlock { Text = "Detecting Discord...", FontSize = 11, Foreground = new SolidColorBrush(TextMuted), Margin = new Thickness(0, 8, 0, 8), TextWrapping = TextWrapping.Wrap };
			connStack.Children.Add(_channelInfo);

			var safeChip = new Border
			{
				Background = new SolidColorBrush(Color.FromArgb(20, 34, 197, 94)),
				BorderBrush = new SolidColorBrush(Color.FromArgb(55, 34, 197, 94)),
				BorderThickness = new Thickness(1),
				CornerRadius = new CornerRadius(7),
				Padding = new Thickness(8, 4, 8, 4)
			};
			var safeGrid = new Grid();
			safeGrid.Children.Add(new TextBlock { Text = "Session Shield", FontSize = 10.5, Foreground = new SolidColorBrush(Color.FromRgb(134, 239, 172)), FontWeight = FontWeights.SemiBold });
			safeGrid.Children.Add(new TextBlock { Text = "Login Safe ✓", FontSize = 10.5, Foreground = new SolidColorBrush(Color.FromRgb(134, 239, 172)), FontWeight = FontWeights.SemiBold, HorizontalAlignment = HorizontalAlignment.Right });
			safeChip.Child = safeGrid;
			connStack.Children.Add(safeChip);
			connCard.Child = connStack;
			Grid.SetRow(connCard, 1);
			sideGrid.Children.Add(connCard);

			// Nav
			var navStack = new StackPanel();
			navStack.Children.Add(MakeNavButton("dashboard", "Quests Dashboard", "M3 13h8V3H3v10zm0 8h8v-6H3v6zm10 0h8V11h-8v10zm0-18v6h8V3h-8z", out _navEligibleBadge));
			navStack.Children.Add(MakeNavButton("engine", "Auto-Detect Engine", "M12 2L2 7l10 5 10-5-10-5zm0 9l2.5-1.25L12 8.5l-2.5 1.25L12 11zm0 2.5l-10-5v4l10 5 10-5v-4l-10 5z", out _navHealthBadge));
			navStack.Children.Add(MakeNavButton("settings", "Settings", "M19.14 12.94a7.43 7.43 0 0 0 .05-.94 7.43 7.43 0 0 0-.05-.94l2.03-1.58a.5.5 0 0 0 .12-.64l-1.92-3.32a.5.5 0 0 0-.61-.22l-2.39.96a7.12 7.12 0 0 0-1.62-.94l-.36-2.54a.48.48 0 0 0-.48-.41h-3.84a.48.48 0 0 0-.48.41l-.36 2.54a7.12 7.12 0 0 0-1.62.94l-2.39-.96a.5.5 0 0 0-.61.22L2.71 8.84a.5.5 0 0 0 .12.64l2.03 1.58a7.43 7.43 0 0 0-.05.94 7.43 7.43 0 0 0 .05.94l-2.03 1.58a.5.5 0 0 0-.12.64l1.92 3.32a.5.5 0 0 0 .61.22l2.39-.96c.5.39 1.04.71 1.62.94l.36 2.54a.48.48 0 0 0 .48.41h3.84a.48.48 0 0 0 .48-.41l.36-2.54a7.12 7.12 0 0 0 1.62-.94l2.39.96a.5.5 0 0 0 .61-.22l1.92-3.32a.5.5 0 0 0-.12-.64l-2.03-1.58zM12 15.5A3.5 3.5 0 1 1 12 8.5a3.5 3.5 0 0 1 0 7z", out _navSettingsBadge, false));
			navStack.Children.Add(MakeNavButton("logs", "Live Console", "M20 4H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V6c0-1.1-.9-2-2-2zM7 15l4-4-4-4v8zm6 2h5v-2h-5v2z", out _navLogBadge));
			Grid.SetRow(navStack, 2);
			sideGrid.Children.Add(navStack);

			// Footer Actions
			var footStack = new StackPanel();
			_btnStartAll = MakeButton("Start All Quests", new LinearGradientBrush(AccentBlurple, AccentPurple, 0), Brushes.White, double.NaN, 36);
			_btnStartAll.IsEnabled = false;
			_btnStartAll.Click += async (s, e) => await StartQuestsAsync(null);

			_btnStopAll = MakeButton("Stop All Quests", Color.FromArgb(40, 239, 68, 68), Color.FromRgb(252, 165, 165), double.NaN, 36);
			_btnStopAll.Visibility = Visibility.Collapsed;
			_btnStopAll.Click += async (s, e) => await StopQuestsAsync();

			footStack.Children.Add(_btnStartAll);
			footStack.Children.Add(_btnStopAll);
			Grid.SetRow(footStack, 3);
			sideGrid.Children.Add(footStack);

			sidebar.Child = sideGrid;
			Grid.SetColumn(sidebar, 0);
			root.Children.Add(sidebar);

			// Main Area
			var mainGrid = new Grid();
			mainGrid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
			mainGrid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });

			// Top Bar (seamless header without dividing line)
			var topbar = new Border
			{
				Background = Brushes.Transparent,
				BorderThickness = new Thickness(0),
				Padding = new Thickness(20, 13, 14, 9)
			};
			_topbarBorder = topbar;
			var topGrid = new Grid();
			topGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
			topGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

			var topLeft = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
			_viewTitle = new TextBlock { Text = "Quests Dashboard", FontSize = 17, FontWeight = FontWeights.Bold, Foreground = new SolidColorBrush(TextPrimary), TextTrimming = TextTrimming.CharacterEllipsis };
			_connMsg = new TextBlock { Text = "Preparing Discord connection...", FontSize = 11.5, Foreground = new SolidColorBrush(TextMuted), Margin = new Thickness(0, 2, 0, 0), TextTrimming = TextTrimming.CharacterEllipsis };
			topLeft.Children.Add(_viewTitle);
			topLeft.Children.Add(_connMsg);
			topGrid.Children.Add(topLeft);

			var topRight = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
			WindowChrome.SetIsHitTestVisibleInChrome(topRight, true);

			_btnScan = MakeButton("Refresh", BgCard, TextPrimary, double.NaN, 30);
			_btnScan.SetResourceReference(Control.BackgroundProperty, "BrushBgCard");
			_btnScan.SetResourceReference(Control.BorderBrushProperty, "BrushBorder");
			_btnScan.Margin = new Thickness(0, 0, 6, 0);
			_btnScan.IsEnabled = false;
			_btnScan.Click += async (s, e) => await ScanQuestsAsync();

			_btnDiagnose = MakeButton("Self-Check", BgCard, TextPrimary, double.NaN, 30);
			_btnDiagnose.SetResourceReference(Control.BackgroundProperty, "BrushBgCard");
			_btnDiagnose.SetResourceReference(Control.BorderBrushProperty, "BrushBorder");
			_btnDiagnose.Margin = new Thickness(0, 0, 12, 0);
			_btnDiagnose.Click += async (s, e) => await DiagnoseAsync();

			var btnMin = MakeButton("", BgPanel, TextMuted, 30, 28);
			btnMin.Content = MakeStrokeIcon("M6 12H18", TextMuted, 11, 1.8);
			btnMin.SetResourceReference(Control.BackgroundProperty, "BrushBgPanel");
			btnMin.SetResourceReference(Control.BorderBrushProperty, "BrushBorder");
			btnMin.Padding = new Thickness(0);
			btnMin.Margin = new Thickness(0, 0, 4, 0);
			btnMin.Click += (s, e) => WindowState = WindowState.Minimized;

			var btnMax = MakeButton("", BgPanel, TextMuted, 30, 28);
			btnMax.Content = MakeStrokeIcon("M6 6H18V18H6Z", TextMuted, 10, 1.6);
			btnMax.SetResourceReference(Control.BackgroundProperty, "BrushBgPanel");
			btnMax.SetResourceReference(Control.BorderBrushProperty, "BrushBorder");
			btnMax.Padding = new Thickness(0);
			btnMax.Margin = new Thickness(0, 0, 4, 0);
			btnMax.Click += (s, e) => WindowState = WindowState == WindowState.Maximized ? WindowState.Normal : WindowState.Maximized;

			var btnClose = MakeButton("", Color.FromArgb(35, 239, 68, 68), Color.FromRgb(252, 165, 165), 30, 28);
			btnClose.Content = MakeStrokeIcon("M6 6L18 18M18 6L6 18", Color.FromRgb(252, 165, 165), 10, 1.8);
			btnClose.Padding = new Thickness(0);
			btnClose.Click += (s, e) => Close();

			topRight.Children.Add(_btnScan);
			topRight.Children.Add(_btnDiagnose);
			topRight.Children.Add(btnMin);
			topRight.Children.Add(btnMax);
			topRight.Children.Add(btnClose);
			Grid.SetColumn(topRight, 1);
			topGrid.Children.Add(topRight);
			topbar.Child = topGrid;
			Grid.SetRow(topbar, 0);
			mainGrid.Children.Add(topbar);

			// Views Host
			var contentHost = new Grid { Margin = new Thickness(20, 16, 16, 16) };
			_views["dashboard"] = BuildDashboardView();
			_views["engine"] = BuildEngineView();
			_views["settings"] = BuildSettingsView();
			_views["logs"] = BuildLogsView();
			foreach (var kv in _views)
			{
				kv.Value.Visibility = kv.Key == "dashboard" ? Visibility.Visible : Visibility.Collapsed;
				contentHost.Children.Add(kv.Value);
			}
			Grid.SetRow(contentHost, 1);
			mainGrid.Children.Add(contentHost);

			Grid.SetColumn(mainGrid, 1);
			root.Children.Add(mainGrid);
			outerFrame.Child = root;
			Content = outerFrame;
			SwitchView("dashboard");
		}

		private UIElement BuildDashboardView()
		{
			var dashGrid = new Grid();
			dashGrid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
			dashGrid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });

			var pinnedTop = new StackPanel();

			// Toast notification banner
			_toastBanner = new Border
			{
				Background = new SolidColorBrush(Color.FromArgb(30, 245, 158, 11)),
				BorderBrush = new SolidColorBrush(Color.FromArgb(95, 245, 158, 11)),
				BorderThickness = new Thickness(1),
				CornerRadius = new CornerRadius(10),
				Padding = new Thickness(12, 8, 12, 8),
				Margin = new Thickness(0, 0, 0, 12),
				Visibility = Visibility.Collapsed
			};
			var toastGrid = new Grid();
			_toastText = new TextBlock { FontSize = 12, Foreground = new SolidColorBrush(TextPrimary), VerticalAlignment = VerticalAlignment.Center, TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 0, 28, 0) };
			var toastClose = MakeButton("✕", Colors.Transparent, TextMuted, 22, 22);
			toastClose.BorderThickness = new Thickness(0);
			toastClose.Padding = new Thickness(0);
			toastClose.HorizontalAlignment = HorizontalAlignment.Right;
			toastClose.Click += (s, e) => _toastBanner.Visibility = Visibility.Collapsed;
			toastGrid.Children.Add(_toastText);
			toastGrid.Children.Add(toastClose);
			_toastBanner.Child = toastGrid;
			pinnedTop.Children.Add(_toastBanner);

			// Active Quest Hero Banner (visible when running)
			_heroBanner = new Border
			{
				Background = new LinearGradientBrush(BgCard, BgPanel, 0),
				BorderBrush = new SolidColorBrush(Color.FromArgb(140, AccentBlurple.R, AccentBlurple.G, AccentBlurple.B)),
				BorderThickness = new Thickness(1),
				CornerRadius = new CornerRadius(12),
				Padding = new Thickness(15, 13, 15, 13),
				Margin = new Thickness(0, 0, 0, 12),
				Visibility = Visibility.Collapsed
			};
			var heroStack = new StackPanel();
			var heroTop = new Grid { Margin = new Thickness(0, 0, 0, 6) };
			heroTop.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
			heroTop.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

			var heroLeft = new StackPanel();
			heroLeft.Children.Add(new TextBlock { Text = "ACTIVE QUEST IN PROGRESS", FontSize = 10, FontWeight = FontWeights.Bold, Foreground = new SolidColorBrush(AccentCyan) });
			_heroTitle = new TextBlock { Text = "Quest Name", FontSize = 15, FontWeight = FontWeights.Bold, Foreground = new SolidColorBrush(TextPrimary), Margin = new Thickness(0, 2, 0, 0), TextTrimming = TextTrimming.CharacterEllipsis };
			_heroMeta = new TextBlock { Text = "", FontSize = 11.5, Foreground = new SolidColorBrush(TextMuted), Margin = new Thickness(0, 2, 0, 0) };
			heroLeft.Children.Add(_heroTitle);
			heroLeft.Children.Add(_heroMeta);
			heroTop.Children.Add(heroLeft);

			var heroRight = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
			_heroCountdown = new TextBlock { Text = "00s left", FontSize = 16, FontWeight = FontWeights.Bold, Foreground = new SolidColorBrush(AccentCyan), Margin = new Thickness(0, 0, 12, 0), VerticalAlignment = VerticalAlignment.Center };
			var btnSkip = MakeButton("Skip", BgCard, TextPrimary, double.NaN, 28);
			btnSkip.SetResourceReference(Control.BackgroundProperty, "BrushBgCard");
			btnSkip.SetResourceReference(Control.BorderBrushProperty, "BrushBorder");
			btnSkip.Margin = new Thickness(0, 0, 6, 0);
			btnSkip.Click += async (s, e) => await SkipCurrentQuestAsync();
			var btnHeroStop = MakeButton("Stop", Color.FromArgb(40, 239, 68, 68), Color.FromRgb(252, 165, 165), double.NaN, 28);
			btnHeroStop.Click += async (s, e) => await StopQuestsAsync();
			heroRight.Children.Add(_heroCountdown);
			heroRight.Children.Add(btnSkip);
			heroRight.Children.Add(btnHeroStop);
			Grid.SetColumn(heroRight, 1);
			heroTop.Children.Add(heroRight);
			heroStack.Children.Add(heroTop);

			_heroBar = new ProgressBar
			{
				Height = 8,
				Style = CreateRoundedProgressStyle(),
				Minimum = 0,
				Maximum = 100,
				Value = 0,
				Foreground = new LinearGradientBrush(AccentBlurple, AccentCyan, 0),
				Background = new SolidColorBrush(Color.FromRgb(34, 42, 64)),
				BorderThickness = new Thickness(0),
				Margin = new Thickness(0, 2, 0, 6)
			};
			heroStack.Children.Add(_heroBar);

			var heroFoot = new Grid();
			_heroQueueEta = new TextBlock { Text = "", FontSize = 11.5, Foreground = new SolidColorBrush(TextMuted) };
			_heroPercent = new TextBlock { Text = "0%", FontSize = 11.5, FontWeight = FontWeights.Bold, Foreground = new SolidColorBrush(TextPrimary), HorizontalAlignment = HorizontalAlignment.Right };
			heroFoot.Children.Add(_heroQueueEta);
			heroFoot.Children.Add(_heroPercent);
			heroStack.Children.Add(heroFoot);
			_heroBanner.Child = heroStack;
			pinnedTop.Children.Add(_heroBanner);
			Grid.SetRow(pinnedTop, 0);
			dashGrid.Children.Add(pinnedTop);

			_dashboardScroll = new ScrollViewer { VerticalScrollBarVisibility = ScrollBarVisibility.Auto, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled };
			var stack = new StackPanel { Margin = new Thickness(0, 0, 8, 0) };

			// KPIs
			var kpiGrid = new UniformGrid { Columns = 4, Margin = new Thickness(0, 0, 0, 14) };
			TextBlock u1, u2, u3;
			kpiGrid.Children.Add(MakeKpiCard("ELIGIBLE", "0", "Ready to run", TextPrimary, out _kpiEligible, out u1));
			kpiGrid.Children.Add(MakeKpiCard("COMPLETED", "0", "Claimed / Ready", AccentGreen, out _kpiDone, out u2));
			kpiGrid.Children.Add(MakeKpiCard("ENGINE HEALTH", "0%", "Auto-discovered", AccentCyan, out _kpiHealth, out u3));
			kpiGrid.Children.Add(MakeKpiCard("STATE", "Idle", "Waiting", TextPrimary, out _kpiState, out _kpiStateSub));
			stack.Children.Add(kpiGrid);

			// Filter + Search bar
			var filterGrid = new Grid { Margin = new Thickness(0, 0, 0, 14) };
			filterGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
			filterGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(210) });

			var filterBar = new StackPanel { Orientation = Orientation.Horizontal };
			filterBar.Children.Add(MakeFilterButton("active", "Active & Ready"));
			filterBar.Children.Add(MakeFilterButton("completed", "Ready to Claim"));
			filterBar.Children.Add(MakeFilterButton("claimed", "Claimed"));
			filterBar.Children.Add(MakeFilterButton("expired", "Expired"));
			filterBar.Children.Add(MakeFilterButton("all", "All"));
			filterGrid.Children.Add(filterBar);

			var searchWrap = new Border
			{
				BorderThickness = new Thickness(1),
				CornerRadius = new CornerRadius(8),
				Padding = new Thickness(9, 4, 9, 4)
			};
			searchWrap.SetResourceReference(Border.BackgroundProperty, "BrushBgPanel");
			searchWrap.SetResourceReference(Border.BorderBrushProperty, "BrushBorder");
			var searchBox = new TextBox
			{
				Background = Brushes.Transparent,
				Foreground = new SolidColorBrush(TextPrimary),
				CaretBrush = new SolidColorBrush(TextPrimary),
				BorderThickness = new Thickness(0),
				FontSize = 12,
				VerticalContentAlignment = VerticalAlignment.Center
			};
			var placeholder = new TextBlock { Text = "Search quests...", FontSize = 12, Foreground = new SolidColorBrush(TextMuted), IsHitTestVisible = false, VerticalAlignment = VerticalAlignment.Center };
			searchBox.TextChanged += (s, e) =>
			{
				_searchQuery = (searchBox.Text ?? "").Trim();
				placeholder.Visibility = string.IsNullOrEmpty(_searchQuery) ? Visibility.Visible : Visibility.Collapsed;
				RebuildQuestCards();
			};
			var searchInner = new Grid();
			searchInner.Children.Add(placeholder);
			searchInner.Children.Add(searchBox);
			searchWrap.Child = searchInner;
			Grid.SetColumn(searchWrap, 1);
			filterGrid.Children.Add(searchWrap);
			stack.Children.Add(filterGrid);

			_emptyQuestsBox = new Border
			{
				BorderThickness = new Thickness(1),
				CornerRadius = new CornerRadius(12),
				Padding = new Thickness(28)
			};
			_emptyQuestsBox.SetResourceReference(Border.BackgroundProperty, "BrushBgPanel");
			_emptyQuestsBox.SetResourceReference(Border.BorderBrushProperty, "BrushBorder");
			_emptyQuestsText = new TextBlock
			{
				Text = "Connecting to Discord and scanning your active quests...",
				FontSize = 13,
				Foreground = new SolidColorBrush(TextMuted),
				TextAlignment = TextAlignment.Center,
				TextWrapping = TextWrapping.Wrap
			};
			_emptyQuestsBox.Child = _emptyQuestsText;
			stack.Children.Add(_emptyQuestsBox);

			_questsGrid = new UniformGrid { Columns = 2 };
			stack.Children.Add(_questsGrid);

			_dashboardScroll.Content = stack;
			Grid.SetRow(_dashboardScroll, 1);
			dashGrid.Children.Add(_dashboardScroll);
			return dashGrid;
		}

		private Button MakeFilterButton(string key, string label)
		{
			var btn = MakeButton(label, BgPanel, TextMuted, double.NaN, 29);
			btn.Margin = new Thickness(0, 0, 7, 0);
			btn.Padding = new Thickness(12, 4, 12, 4);
			btn.FontSize = 12;
			btn.Click += (s, e) =>
			{
				_activeFilter = key;
				UpdateFilterButtons();
				RebuildQuestCards();
			};
			_filterButtons[key] = btn;
			UpdateFilterButtons();
			return btn;
		}

		private void UpdateFilterButtons()
		{
			foreach (var kv in _filterButtons)
			{
				bool active = kv.Key == _activeFilter;
				kv.Value.Background = new SolidColorBrush(active ? Color.FromArgb(44, AccentBlurple.R, AccentBlurple.G, AccentBlurple.B) : BgPanel);
				kv.Value.BorderBrush = new SolidColorBrush(active ? AccentBlurple : BorderSubtle);
				kv.Value.Foreground = new SolidColorBrush(active ? Colors.White : TextMuted);
			}
		}

		private UIElement BuildEngineView()
		{
			var scroll = new ScrollViewer { VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
			var stack = new StackPanel { Margin = new Thickness(0, 0, 8, 0) };

			var panel = new Border
			{
				BorderThickness = new Thickness(1),
				CornerRadius = new CornerRadius(12),
				Padding = new Thickness(16),
				Margin = new Thickness(0, 0, 0, 12)
			};
			panel.SetResourceReference(Border.BackgroundProperty, "BrushBgPanel");
			panel.SetResourceReference(Border.BorderBrushProperty, "BrushBorder");
			var pStack = new StackPanel();
			pStack.Children.Add(new TextBlock { Text = "Self-Healing Multi-Layer Discovery Engine", FontSize = 14.5, FontWeight = FontWeights.Bold, Foreground = new SolidColorBrush(TextPrimary) });
			pStack.Children.Add(new TextBlock
			{
				Text = "Automatically resolves Discord internals across 4 fallback layers: Fast Path -> Deep Signature Scan -> Flux Store Graph -> Native Fetch API Adapter.",
				FontSize = 12,
				Foreground = new SolidColorBrush(TextMuted),
				TextWrapping = TextWrapping.Wrap,
				Margin = new Thickness(0, 4, 0, 12)
			});

			var roles = new Dictionary<string, string>
			{
				{ "QuestsStore", "Reads active quest progress & enrollment" },
				{ "api", "Executes authenticated Discord quest requests" },
				{ "FluxDispatcher", "Subscribes to heartbeat & game state events" },
				{ "RunningGameStore", "Desktop game hook (PLAY_ON_DESKTOP)" },
				{ "ApplicationStreamingStore", "Stream hook (STREAM_ON_DESKTOP)" },
				{ "ChannelStore", "Private channel resolver (PLAY_ACTIVITY)" },
				{ "GuildChannelStore", "Voice channel resolver (PLAY_ACTIVITY)" },
				{ "GamesActionCreators", "Embedded activity launcher (ACHIEVEMENT_IN_ACTIVITY)" }
			};

			var modGrid = new UniformGrid { Columns = 2 };
			foreach (var kv in roles)
			{
				var card = new Border
				{
					BorderThickness = new Thickness(1),
					CornerRadius = new CornerRadius(10),
					Padding = new Thickness(12),
					Margin = new Thickness(0, 0, 8, 8)
				};
				card.SetResourceReference(Border.BackgroundProperty, "BrushBgCard");
				card.SetResourceReference(Border.BorderBrushProperty, "BrushBorder");
				var g = new Grid();
				g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
				g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

				var left = new StackPanel();
				left.Children.Add(new TextBlock { Text = kv.Key, FontSize = 12.5, FontWeight = FontWeights.SemiBold, Foreground = new SolidColorBrush(TextPrimary) });
				left.Children.Add(new TextBlock { Text = kv.Value, FontSize = 11, Foreground = new SolidColorBrush(TextMuted), TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 2, 6, 0) });
				g.Children.Add(left);

				var badgeText = new TextBlock { Text = "missing", FontSize = 11, FontWeight = FontWeights.Bold, Foreground = new SolidColorBrush(AccentRed) };
				var badge = new Border
				{
					Background = new SolidColorBrush(Color.FromArgb(35, 239, 68, 68)),
					CornerRadius = new CornerRadius(6),
					Padding = new Thickness(8, 3, 8, 3),
					VerticalAlignment = VerticalAlignment.Center,
					Child = badgeText
				};
				Grid.SetColumn(badge, 1);
				g.Children.Add(badge);

				_moduleBadges[kv.Key] = badge;
				_moduleBadgeTexts[kv.Key] = badgeText;
				card.Child = g;
				modGrid.Children.Add(card);
			}
			pStack.Children.Add(modGrid);
			panel.Child = pStack;
			stack.Children.Add(panel);

			scroll.Content = stack;
			return scroll;
		}

		private UIElement BuildSettingsView()
		{
			var scroll = new ScrollViewer { VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
			var outer = new StackPanel { Margin = new Thickness(0, 0, 8, 0) };

			var themePanel = new Border
			{
				BorderThickness = new Thickness(1),
				CornerRadius = new CornerRadius(12),
				Padding = new Thickness(18),
				Margin = new Thickness(0, 0, 0, 12)
			};
			themePanel.SetResourceReference(Border.BackgroundProperty, "BrushBgPanel");
			themePanel.SetResourceReference(Border.BorderBrushProperty, "BrushBorder");
			var themeStack = new StackPanel();
			themeStack.Children.Add(new TextBlock { Text = "Studio Theme", FontSize = 14.5, FontWeight = FontWeights.Bold, Margin = new Thickness(0, 0, 0, 4) });
			themeStack.Children.Add(new TextBlock { Text = "Switch color theme instantly across the entire application.", FontSize = 12, Foreground = new SolidColorBrush(TextMuted), Margin = new Thickness(0, 0, 0, 12) });

			var themeGrid = new UniformGrid { Columns = 4 };
			for (int i = 0; i < Themes.Length; i++)
			{
				int idx = i;
				var t = Themes[i];
				var swatch = new Border
				{
					Width = 14,
					Height = 14,
					CornerRadius = new CornerRadius(4),
					Background = new LinearGradientBrush(t.Accent, t.Accent2, 45),
					Margin = new Thickness(0, 0, 8, 0),
					VerticalAlignment = VerticalAlignment.Center
				};
				var row = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Center };
				row.Children.Add(swatch);
				row.Children.Add(new TextBlock { Text = t.Name, FontSize = 12, FontWeight = FontWeights.SemiBold, VerticalAlignment = VerticalAlignment.Center });
				var tBtn = MakeButton("", t.BgCard, TextPrimary, double.NaN, 36);
				tBtn.Content = row;
				tBtn.Margin = new Thickness(0, 0, 8, 0);
				tBtn.Click += (s, e) => ApplyTheme(idx);
				_themeButtons[t.Id] = tBtn;
				themeGrid.Children.Add(tBtn);
			}
			themeStack.Children.Add(themeGrid);
			themePanel.Child = themeStack;
			outer.Children.Add(themePanel);

			var panel = new Border
			{
				BorderThickness = new Thickness(1),
				CornerRadius = new CornerRadius(12),
				Padding = new Thickness(18)
			};
			panel.SetResourceReference(Border.BackgroundProperty, "BrushBgPanel");
			panel.SetResourceReference(Border.BorderBrushProperty, "BrushBorder");
			var stack = new StackPanel();
			stack.Children.Add(new TextBlock { Text = "Automation & Claim Behavior", FontSize = 14.5, FontWeight = FontWeights.Bold, Margin = new Thickness(0, 0, 0, 4) });
			stack.Children.Add(new TextBlock { Text = "Changes apply immediately to future quest runs.", FontSize = 12, Foreground = new SolidColorBrush(TextMuted), Margin = new Thickness(0, 0, 0, 12) });

			stack.Children.Add(MakeSettingRow("Auto-Start on Launch", "Begin completing eligible quests as soon as Discord connects.", _options.AutoStart, v => { _options.AutoStart = v; SaveSettings(); }));
			stack.Children.Add(MakeSettingRow("Auto-Enroll Unaccepted Quests", "Accept eligible quests automatically before tracking progress.", _options.AutoEnroll, v => { _options.AutoEnroll = v; SaveSettings(); }));
			stack.Children.Add(MakeSettingRow("Auto-Claim Completed Rewards", "Automatically claim rewards as soon as quests finish (only opens Discord if manual verification is needed).", _options.AutoClaim, v => { _options.AutoClaim = v; SaveSettings(); }));
			stack.Children.Add(MakeSettingRow("Launch Activity Quests (1-by-1)", "After auto-completable quests finish, launch Launch Quest activities (e.g. Dune) in Discord 1-by-1 and claim on completion.", _options.AutoLaunchActivities, v => { _options.AutoLaunchActivities = v; SaveSettings(); }));
			stack.Children.Add(MakeTaskToggle("Video Watch Quests (WATCH_VIDEO)", "WATCH_VIDEO"));
			stack.Children.Add(MakeTaskToggle("Mobile Video Quests (WATCH_VIDEO_ON_MOBILE)", "WATCH_VIDEO_ON_MOBILE"));
			stack.Children.Add(MakeTaskToggle("Play on Desktop Quests (PLAY_ON_DESKTOP)", "PLAY_ON_DESKTOP"));
			stack.Children.Add(MakeTaskToggle("Stream on Desktop Quests (STREAM_ON_DESKTOP)", "STREAM_ON_DESKTOP"));
			stack.Children.Add(MakeTaskToggle("Play Activity Quests (PLAY_ACTIVITY)", "PLAY_ACTIVITY"));
			stack.Children.Add(MakeTaskToggle("Interactive Launch Quests (ACHIEVEMENT_IN_ACTIVITY)", "ACHIEVEMENT_IN_ACTIVITY"));

			panel.Child = stack;
			outer.Children.Add(panel);

			var updatePanel = new Border
			{
				BorderThickness = new Thickness(1),
				CornerRadius = new CornerRadius(12),
				Padding = new Thickness(18),
				Margin = new Thickness(0, 12, 0, 0)
			};
			updatePanel.SetResourceReference(Border.BackgroundProperty, "BrushBgPanel");
			updatePanel.SetResourceReference(Border.BorderBrushProperty, "BrushBorder");
			var uStack = new StackPanel();
			uStack.Children.Add(new TextBlock { Text = "App Updates", FontSize = 14.5, FontWeight = FontWeights.Bold, Margin = new Thickness(0, 0, 0, 4) });
			uStack.Children.Add(new TextBlock { Text = "Current version: v" + AppVersion + " (GitHub: DiscordAllQuestCompleter)", FontSize = 12, Foreground = new SolidColorBrush(TextMuted), Margin = new Thickness(0, 0, 0, 8) });

			_updateStatusText = new TextBlock
			{
				Text = "Click 'Check for Updates' to see if a newer release is available.",
				FontSize = 12,
				Foreground = new SolidColorBrush(TextMuted),
				TextWrapping = TextWrapping.Wrap,
				Margin = new Thickness(0, 0, 0, 12)
			};
			uStack.Children.Add(_updateStatusText);

			var uBtnRow = new StackPanel { Orientation = Orientation.Horizontal };
			_btnCheckUpdates = MakeButton("Check for Updates", BgCard, TextPrimary, double.NaN, 32);
			_btnCheckUpdates.SetResourceReference(Control.BackgroundProperty, "BrushBgCard");
			_btnCheckUpdates.SetResourceReference(Control.BorderBrushProperty, "BrushBorder");
			_btnCheckUpdates.Margin = new Thickness(0, 0, 8, 0);
			_btnCheckUpdates.Click += async (s, e) => await CheckForUpdatesAsync(false);

			_btnInstallUpdate = MakeButton("Download & Update", AccentBlurple, Colors.White, double.NaN, 32);
			_btnInstallUpdate.BorderThickness = new Thickness(0);
			_btnInstallUpdate.Margin = new Thickness(0, 0, 8, 0);
			_btnInstallUpdate.Visibility = Visibility.Collapsed;
			_btnInstallUpdate.Click += async (s, e) => await InstallUpdateAsync();

			_btnOpenRelease = MakeButton("Open Release Page", BgCard, TextPrimary, double.NaN, 32);
			_btnOpenRelease.SetResourceReference(Control.BackgroundProperty, "BrushBgCard");
			_btnOpenRelease.SetResourceReference(Control.BorderBrushProperty, "BrushBorder");
			_btnOpenRelease.Visibility = Visibility.Collapsed;
			_btnOpenRelease.Click += (s, e) =>
			{
				try { Process.Start(new ProcessStartInfo { FileName = _latestReleaseHtmlUrl ?? GitHubReleasesPageUrl, UseShellExecute = true }); }
				catch { }
			};

			uBtnRow.Children.Add(_btnCheckUpdates);
			uBtnRow.Children.Add(_btnInstallUpdate);
			uBtnRow.Children.Add(_btnOpenRelease);
			uStack.Children.Add(uBtnRow);
			updatePanel.Child = uStack;
			outer.Children.Add(updatePanel);

			scroll.Content = outer;
			UpdateThemeButtons();
			return scroll;
		}

		private void UpdateThemeResources()
		{
			var t = Themes[_themeIndex];
			BgRoot = t.BgRoot;
			BgSidebar = t.BgSidebar;
			BgPanel = t.BgPanel;
			BgCard = t.BgCard;
			BorderSubtle = t.Border;
			AccentBlurple = t.Accent;
			AccentSecondary = t.Accent2;

			Resources["BrushBgRoot"] = new SolidColorBrush(BgRoot);
			Resources["BrushBgSidebar"] = new SolidColorBrush(BgSidebar);
			Resources["BrushBgPanel"] = new SolidColorBrush(BgPanel);
			Resources["BrushBgCard"] = new SolidColorBrush(BgCard);
			Resources["BrushBorder"] = new SolidColorBrush(BorderSubtle);
		}

		private void UpdateThemeButtons()
		{
			var current = Themes[_themeIndex];
			foreach (var kv in _themeButtons)
			{
				bool active = kv.Key == current.Id;
				kv.Value.BorderBrush = new SolidColorBrush(active ? AccentBlurple : BorderSubtle);
				kv.Value.BorderThickness = new Thickness(active ? 1.5 : 1);
			}
		}

		private void ApplyTheme(int index)
		{
			_themeIndex = Math.Max(0, Math.Min(Themes.Length - 1, index));
			_brushCache.Clear();
			SaveSettings();
			UpdateThemeResources();
			Background = new SolidColorBrush(BgRoot);
			if (_logoBorder != null)
			{
				_logoBorder.Background = new LinearGradientBrush(AccentBlurple, AccentSecondary, 45);
			}
			if (_logoCoreMark != null) _logoCoreMark.Fill = new SolidColorBrush(AccentBlurple);
			if (_btnStartAll != null) _btnStartAll.Background = new LinearGradientBrush(AccentBlurple, AccentSecondary, 0);
			if (_heroBanner != null)
			{
				_heroBanner.Background = new LinearGradientBrush(BgCard, BgPanel, 0);
				_heroBanner.BorderBrush = new SolidColorBrush(Color.FromArgb(140, AccentBlurple.R, AccentBlurple.G, AccentBlurple.B));
			}
			if (_heroBar != null) _heroBar.Foreground = new LinearGradientBrush(AccentBlurple, AccentSecondary, 0);
			UpdateFilterButtons();
			UpdateThemeButtons();
			SwitchView(_currentView);
			RebuildQuestCards();
			try { Icon = CreateBrandWindowIcon(); } catch { }
		}

		private UIElement BuildLogsView()
		{
			var g = new Grid();
			g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
			g.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });

			var bar = new Grid { Margin = new Thickness(0, 0, 0, 10) };
			bar.Children.Add(new TextBlock { Text = "Real-time diagnostic and quest runner events", FontSize = 12, Foreground = new SolidColorBrush(TextMuted), VerticalAlignment = VerticalAlignment.Center });
			var btnClear = MakeButton("Clear Console", BgCard, TextPrimary, double.NaN, 28);
			btnClear.SetResourceReference(Control.BackgroundProperty, "BrushBgCard");
			btnClear.SetResourceReference(Control.BorderBrushProperty, "BrushBorder");
			btnClear.HorizontalAlignment = HorizontalAlignment.Right;
			btnClear.Click += (s, e) =>
			{
				_logsStack.Children.Clear();
				_logCount = 0;
				_navLogBadge.Text = "0";
			};
			bar.Children.Add(btnClear);
			g.Children.Add(bar);

			var box = new Border
			{
				Background = new SolidColorBrush(Color.FromRgb(7, 9, 14)),
				BorderBrush = new SolidColorBrush(BorderSubtle),
				BorderThickness = new Thickness(1),
				CornerRadius = new CornerRadius(12),
				Padding = new Thickness(12)
			};
			_logsStack = new StackPanel();
			_logsScroll = new ScrollViewer { Content = _logsStack, VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
			box.Child = _logsScroll;
			Grid.SetRow(box, 1);
			g.Children.Add(box);
			return g;
		}

		private Border MakeKpiCard(string label, string val, string sub, Color valColor, out TextBlock valBlock, out TextBlock subBlock)
		{
			var card = new Border
			{
				BorderThickness = new Thickness(1),
				CornerRadius = new CornerRadius(10),
				Padding = new Thickness(12),
				Margin = new Thickness(0, 0, 8, 0)
			};
			card.SetResourceReference(Border.BackgroundProperty, "BrushBgPanel");
			card.SetResourceReference(Border.BorderBrushProperty, "BrushBorder");
			var s = new StackPanel();
			s.Children.Add(new TextBlock { Text = label, FontSize = 10, FontWeight = FontWeights.SemiBold, Foreground = new SolidColorBrush(TextMuted) });
			valBlock = new TextBlock { Text = val, FontSize = 20, FontWeight = FontWeights.Bold, Foreground = new SolidColorBrush(valColor), Margin = new Thickness(0, 4, 0, 2) };
			subBlock = new TextBlock { Text = sub, FontSize = 11, Foreground = new SolidColorBrush(TextMuted), TextTrimming = TextTrimming.CharacterEllipsis };
			s.Children.Add(valBlock);
			s.Children.Add(subBlock);
			card.Child = s;
			return card;
		}

		private Button MakeNavButton(string key, string label, string iconPath, out TextBlock badgeText, bool showBadge = true)
		{
			var g = new Grid();
			g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
			g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
			g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

			var icon = MakeIcon(iconPath, TextMuted, 13);
			icon.Margin = new Thickness(0, 0, 9, 0);
			Grid.SetColumn(icon, 0);
			g.Children.Add(icon);

			var txt = new TextBlock { Text = label, FontSize = 12.5, FontWeight = FontWeights.SemiBold, VerticalAlignment = VerticalAlignment.Center };
			Grid.SetColumn(txt, 1);
			g.Children.Add(txt);

			badgeText = new TextBlock { Text = "0", FontSize = 10.5, Foreground = new SolidColorBrush(TextPrimary), FontWeight = FontWeights.SemiBold };
			var badge = new Border
			{
				Background = new SolidColorBrush(Color.FromArgb(24, 255, 255, 255)),
				CornerRadius = new CornerRadius(6),
				Padding = new Thickness(6, 1, 6, 1),
				Visibility = showBadge ? Visibility.Visible : Visibility.Collapsed,
				Child = badgeText
			};
			Grid.SetColumn(badge, 2);
			g.Children.Add(badge);

			var btn = new Button
			{
				Content = g,
				Style = CreateDarkButtonStyle(8),
				HorizontalContentAlignment = HorizontalAlignment.Stretch,
				Background = Brushes.Transparent,
				Foreground = new SolidColorBrush(TextMuted),
				BorderThickness = new Thickness(1),
				BorderBrush = Brushes.Transparent,
				Padding = new Thickness(10, 9, 10, 9),
				Margin = new Thickness(0, 0, 0, 4),
				Cursor = System.Windows.Input.Cursors.Hand
			};
			btn.Click += (s, e) => SwitchView(key);
			_navButtons[key] = btn;
			return btn;
		}

		private static Style CreateDarkButtonStyle(double radius)
		{
			var style = new Style(typeof(Button));
			var template = new ControlTemplate(typeof(Button));
			var border = new FrameworkElementFactory(typeof(Border));
			border.SetValue(Border.BackgroundProperty, new TemplateBindingExtension(Button.BackgroundProperty));
			border.SetValue(Border.BorderBrushProperty, new TemplateBindingExtension(Button.BorderBrushProperty));
			border.SetValue(Border.BorderThicknessProperty, new TemplateBindingExtension(Button.BorderThicknessProperty));
			border.SetValue(Border.CornerRadiusProperty, new CornerRadius(radius));
			border.SetValue(Border.PaddingProperty, new TemplateBindingExtension(Button.PaddingProperty));

			var cp = new FrameworkElementFactory(typeof(ContentPresenter));
			cp.SetValue(ContentPresenter.HorizontalAlignmentProperty, new TemplateBindingExtension(Button.HorizontalContentAlignmentProperty));
			cp.SetValue(ContentPresenter.VerticalAlignmentProperty, VerticalAlignment.Center);
			border.AppendChild(cp);
			template.VisualTree = border;

			var hoverTrigger = new Trigger { Property = UIElement.IsMouseOverProperty, Value = true };
			hoverTrigger.Setters.Add(new Setter(UIElement.OpacityProperty, 0.88));
			template.Triggers.Add(hoverTrigger);

			var disabledTrigger = new Trigger { Property = UIElement.IsEnabledProperty, Value = false };
			disabledTrigger.Setters.Add(new Setter(UIElement.OpacityProperty, 0.45));
			template.Triggers.Add(disabledTrigger);

			style.Setters.Add(new Setter(Control.TemplateProperty, template));
			return style;
		}

		private static Style CreateRoundedProgressStyle()
		{
			var style = new Style(typeof(ProgressBar));
			var template = new ControlTemplate(typeof(ProgressBar));

			var track = new FrameworkElementFactory(typeof(Border));
			track.Name = "PART_Track";
			track.SetValue(Border.BackgroundProperty, new TemplateBindingExtension(ProgressBar.BackgroundProperty));
			track.SetValue(Border.CornerRadiusProperty, new CornerRadius(4));
			track.SetValue(UIElement.ClipToBoundsProperty, true);

			var grid = new FrameworkElementFactory(typeof(Grid));
			var indicator = new FrameworkElementFactory(typeof(Border));
			indicator.Name = "PART_Indicator";
			indicator.SetValue(FrameworkElement.HorizontalAlignmentProperty, HorizontalAlignment.Left);
			indicator.SetValue(Border.BackgroundProperty, new TemplateBindingExtension(ProgressBar.ForegroundProperty));
			indicator.SetValue(Border.CornerRadiusProperty, new CornerRadius(4));

			grid.AppendChild(indicator);
			track.AppendChild(grid);
			template.VisualTree = track;

			style.Setters.Add(new Setter(Control.TemplateProperty, template));
			return style;
		}

		private Style CreateToggleSwitchStyle()
		{
			var style = new Style(typeof(CheckBox));
			var template = new ControlTemplate(typeof(CheckBox));

			var track = new FrameworkElementFactory(typeof(Border));
			track.Name = "track";
			track.SetValue(FrameworkElement.WidthProperty, 40.0);
			track.SetValue(FrameworkElement.HeightProperty, 22.0);
			track.SetValue(Border.CornerRadiusProperty, new CornerRadius(11));
			track.SetValue(Border.BackgroundProperty, new SolidColorBrush(Color.FromRgb(42, 50, 72)));
			track.SetValue(Border.PaddingProperty, new Thickness(3));

			var thumb = new FrameworkElementFactory(typeof(Ellipse));
			thumb.Name = "thumb";
			thumb.SetValue(FrameworkElement.WidthProperty, 16.0);
			thumb.SetValue(FrameworkElement.HeightProperty, 16.0);
			thumb.SetValue(Shape.FillProperty, Brushes.White);
			thumb.SetValue(FrameworkElement.HorizontalAlignmentProperty, HorizontalAlignment.Left);
			track.AppendChild(thumb);
			template.VisualTree = track;

			var checkedTrigger = new Trigger { Property = ToggleButton.IsCheckedProperty, Value = true };
			checkedTrigger.Setters.Add(new Setter(Border.BackgroundProperty, new SolidColorBrush(AccentBlurple), "track"));
			checkedTrigger.Setters.Add(new Setter(FrameworkElement.HorizontalAlignmentProperty, HorizontalAlignment.Right, "thumb"));
			template.Triggers.Add(checkedTrigger);

			style.Setters.Add(new Setter(Control.TemplateProperty, template));
			return style;
		}

		private Button MakeButton(string text, Color bg, Color fg, double width, double height)
		{
			return MakeButton(text, new SolidColorBrush(bg), new SolidColorBrush(fg), width, height);
		}

		private Button MakeButton(string text, Brush bg, Brush fg, double width, double height)
		{
			var btn = new Button
			{
				Content = text,
				Style = CreateDarkButtonStyle(8),
				Background = bg,
				Foreground = fg,
				BorderBrush = new SolidColorBrush(BorderSubtle),
				BorderThickness = new Thickness(1),
				Padding = new Thickness(12, 4, 12, 4),
				Height = height,
				FontSize = 12,
				FontWeight = FontWeights.SemiBold,
				HorizontalContentAlignment = HorizontalAlignment.Center,
				Cursor = System.Windows.Input.Cursors.Hand
			};
			if (!double.IsNaN(width)) btn.Width = width;
			return btn;
		}

		private Border BuildStudioLogo(double size, double cornerRadius, bool trackSidebarCore)
		{
			var frame = new Border
			{
				Width = size,
				Height = size,
				CornerRadius = new CornerRadius(cornerRadius),
				Background = new LinearGradientBrush(AccentBlurple, AccentSecondary, 45),
				BorderBrush = new SolidColorBrush(Color.FromArgb(72, 255, 255, 255)),
				BorderThickness = new Thickness(1)
			};

			var canvas = new Canvas { Width = 24, Height = 24 };
			// Outer faceted hexagon shield
			canvas.Children.Add(new System.Windows.Shapes.Path
			{
				Data = Geometry.Parse("M12 2.2L20.5 7V17L12 21.8L3.5 17V7Z"),
				Fill = new SolidColorBrush(Color.FromArgb(42, 255, 255, 255)),
				Stroke = new SolidColorBrush(Color.FromArgb(185, 255, 255, 255)),
				StrokeThickness = 1.25
			});
			// Inner 4-point quest star emblem
			canvas.Children.Add(new System.Windows.Shapes.Path
			{
				Data = Geometry.Parse("M12 4.8L14.1 9.9L19.2 12L14.1 14.1L12 19.2L9.9 14.1L4.8 12L9.9 9.9Z"),
				Fill = Brushes.White
			});
			// Glowing prism core diamond
			var core = new System.Windows.Shapes.Path
			{
				Data = Geometry.Parse("M12 9.5L14.5 12L12 14.5L9.5 12Z"),
				Fill = new SolidColorBrush(AccentBlurple)
			};
			if (trackSidebarCore) _logoCoreMark = core;
			canvas.Children.Add(core);

			frame.Child = new Viewbox
			{
				Width = size * 0.68,
				Height = size * 0.68,
				Child = canvas
			};
			return frame;
		}

		private BitmapSource CreateBrandWindowIcon()
		{
			var visual = BuildStudioLogo(64, 16, false);
			visual.Effect = null;
			visual.Measure(new Size(64, 64));
			visual.Arrange(new Rect(0, 0, 64, 64));
			visual.UpdateLayout();
			var rtb = new RenderTargetBitmap(64, 64, 96, 96, PixelFormats.Pbgra32);
			rtb.Render(visual);
			return BitmapFrame.Create(rtb);
		}

		private static UIElement MakeStrokeIcon(string data, Color color, double size, double thickness)
		{
			var path = new System.Windows.Shapes.Path
			{
				Data = Geometry.Parse(data),
				Stroke = new SolidColorBrush(color),
				StrokeThickness = thickness,
				StrokeStartLineCap = PenLineCap.Round,
				StrokeEndLineCap = PenLineCap.Round,
				StrokeLineJoin = PenLineJoin.Round
			};
			return new Viewbox
			{
				Width = size,
				Height = size,
				Child = path
			};
		}

		private Border MakeSettingRow(string title, string desc, bool initial, Action<bool> onChanged)
		{
			var row = new Border
			{
				BorderThickness = new Thickness(1),
				CornerRadius = new CornerRadius(10),
				Padding = new Thickness(13),
				Margin = new Thickness(0, 0, 0, 8)
			};
			row.SetResourceReference(Border.BackgroundProperty, "BrushBgCard");
			row.SetResourceReference(Border.BorderBrushProperty, "BrushBorder");
			var g = new Grid();
			g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
			g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

			var left = new StackPanel();
			left.Children.Add(new TextBlock { Text = title, FontSize = 13, FontWeight = FontWeights.SemiBold, Foreground = new SolidColorBrush(TextPrimary) });
			left.Children.Add(new TextBlock { Text = desc, FontSize = 11.5, Foreground = new SolidColorBrush(TextMuted), Margin = new Thickness(0, 2, 12, 0), TextWrapping = TextWrapping.Wrap });
			g.Children.Add(left);

			var cb = new CheckBox
			{
				Style = CreateToggleSwitchStyle(),
				IsChecked = initial,
				VerticalAlignment = VerticalAlignment.Center,
				Cursor = System.Windows.Input.Cursors.Hand
			};
			cb.Checked += (s, e) => onChanged(true);
			cb.Unchecked += (s, e) => onChanged(false);
			Grid.SetColumn(cb, 1);
			g.Children.Add(cb);

			row.Child = g;
			return row;
		}

		private Border MakeTaskToggle(string title, string taskName)
		{
			return MakeSettingRow(title, "Include this quest category in automated runs.", _options.EnabledTasks.Contains(taskName), enabled =>
			{
				if (enabled && !_options.EnabledTasks.Contains(taskName)) _options.EnabledTasks.Add(taskName);
				else if (!enabled) _options.EnabledTasks.Remove(taskName);
				SaveSettings();
			});
		}

		private static string GetSettingsFilePath()
		{
			string dir = System.IO.Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "DiscordQuestStudio");
			return System.IO.Path.Combine(dir, "settings.json");
		}

		private void LoadSettings()
		{
			try
			{
				string path = GetSettingsFilePath();
				if (!File.Exists(path)) return;
				var dict = _json.Deserialize<Dictionary<string, object>>(File.ReadAllText(path, Encoding.UTF8));
				if (dict == null) return;

				if (dict.ContainsKey("themeIndex"))
				{
					int idx = GetInt(dict, "themeIndex");
					if (idx >= 0 && idx < Themes.Length) _themeIndex = idx;
				}
				if (dict.ContainsKey("autoStart")) _options.AutoStart = GetBool(dict, "autoStart");
				if (dict.ContainsKey("autoEnroll")) _options.AutoEnroll = GetBool(dict, "autoEnroll");
				if (dict.ContainsKey("autoClaim")) _options.AutoClaim = GetBool(dict, "autoClaim");
				if (dict.ContainsKey("autoLaunchActivities")) _options.AutoLaunchActivities = GetBool(dict, "autoLaunchActivities");

				object tasksObj;
				if (dict.TryGetValue("enabledTasks", out tasksObj) && tasksObj is IEnumerable && !(tasksObj is string))
				{
					var loaded = new List<string>();
					foreach (var t in (IEnumerable)tasksObj)
					{
						var ts = t as string;
						if (!string.IsNullOrEmpty(ts) && !loaded.Contains(ts)) loaded.Add(ts);
					}
					if (loaded.Count > 0) _options.EnabledTasks = loaded;
				}
			}
			catch { }
		}

		private void SaveSettings()
		{
			try
			{
				string path = GetSettingsFilePath();
				string dir = System.IO.Path.GetDirectoryName(path);
				if (!string.IsNullOrEmpty(dir) && !Directory.Exists(dir)) Directory.CreateDirectory(dir);
				var payload = new Dictionary<string, object>
				{
					{ "themeIndex", _themeIndex },
					{ "autoStart", _options.AutoStart },
					{ "autoEnroll", _options.AutoEnroll },
					{ "autoClaim", _options.AutoClaim },
					{ "autoLaunchActivities", _options.AutoLaunchActivities },
					{ "enabledTasks", _options.EnabledTasks.ToArray() }
				};
				File.WriteAllText(path, _json.Serialize(payload), Encoding.UTF8);
			}
			catch { }
		}

		private void SwitchView(string key)
		{
			_currentView = key;
			foreach (var kv in _views)
			{
				kv.Value.Visibility = kv.Key == key ? Visibility.Visible : Visibility.Collapsed;
			}
			foreach (var kv in _navButtons)
			{
				bool active = kv.Key == key;
				kv.Value.Background = active ? new SolidColorBrush(Color.FromArgb(40, 88, 101, 242)) : Brushes.Transparent;
				kv.Value.BorderBrush = active ? new SolidColorBrush(Color.FromArgb(95, 88, 101, 242)) : Brushes.Transparent;
				kv.Value.Foreground = new SolidColorBrush(active ? Colors.White : TextMuted);
			}
			var titles = new Dictionary<string, string>
			{
				{ "dashboard", "Quests Dashboard" },
				{ "engine", "Auto-Detect & Self-Healing Engine" },
				{ "settings", "Automation Settings" },
				{ "logs", "Live Engine Console" }
			};
			_viewTitle.Text = titles.ContainsKey(key) ? titles[key] : "Quest Studio";
			if (key == "logs" && _logsScroll != null)
			{
				try { _logsScroll.ScrollToEnd(); } catch { }
			}
		}

		private void ShowToast(string level, string text)
		{
			Color c = level == "success" ? AccentGreen : AccentAmber;
			_toastBanner.Background = new SolidColorBrush(Color.FromArgb(30, c.R, c.G, c.B));
			_toastBanner.BorderBrush = new SolidColorBrush(Color.FromArgb(95, c.R, c.G, c.B));
			_toastText.Text = text;
			_toastBanner.Visibility = Visibility.Visible;
		}

		private void WireCdpEvents()
		{
			_cdp.OnBridgeEvent += (evtType, payload) =>
			{
				if (_isShuttingDown) return;
				Dispatcher.BeginInvoke(new Action(() =>
				{
					try { HandleBridgeEvent(evtType, payload); }
					catch (Exception ex) { AppendLog("ERROR", "UI event error: " + ex.Message); }
				}));
			};

			_cdp.OnEvalCompleted += (id) =>
			{
				if (id == 100)
				{
					var unusedScan = ScanQuestsAsync();
				}
				else if (id == 4 && _stopAckTcs != null)
				{
					_stopAckTcs.TrySetResult(true);
				}
			};

			_cdp.OnDisconnected += () =>
			{
				if (!_isShuttingDown)
				{
					Dispatcher.BeginInvoke(new Action(() =>
					{
						SetConnectionState("error", "Discord closed or disconnected. Click ↻ to reconnect.");
						_isRunning = false;
						_activeQuestId = null;
						_watchingActivityId = null;
						UpdateHeroBanner();
						UpdateRunnerButtons();
						AppendLog("DISCONNECTED", "Discord window closed.");
					}));
				}
			};
		}

		private async Task ConnectDiscordAsync()
		{
			if (_isConnecting || _isShuttingDown) return;
			_isConnecting = true;

			try
			{
				_cdp.Dispose();
				_isRunning = false;
				_activeQuestId = null;
				_watchingActivityId = null;
				_autoStartAttempted = false;
				UpdateHeroBanner();
				_toastBanner.Visibility = Visibility.Collapsed;
				SetConnectionState("connecting", "Preparing Discord debug bridge...");
				UpdateRunnerButtons();

				var session = await DiscordLauncher.EnsureDiscordDebugReadyAsync((tag, msg) =>
				{
					Dispatcher.BeginInvoke(new Action(() =>
					{
						AppendLog(tag, msg);
						_connMsg.Text = msg;
						if (_quests.Count == 0 && _emptyQuestsText != null) _emptyQuestsText.Text = msg;
					}));
				});

				_debugPort = session.Port;
				_channelName = session.Channel;
				_channelInfo.Text = _channelName + " • Port " + _debugPort;

				if (session.Page == null || string.IsNullOrEmpty(session.Page.WebSocketDebuggerUrl))
				{
					throw new Exception("Discord page WebSocket URL not found.");
				}

				await _cdp.ConnectAsync(session.Page.WebSocketDebuggerUrl);
				await _cdp.EvaluateAsync(_payloadScript, false, 100);
			}
			catch (Exception ex)
			{
				SetConnectionState("error", ex.Message);
				ShowToast("warn", ex.Message);
				AppendLog("FATAL", ex.Message);
			}
			finally
			{
				_isConnecting = false;
			}
		}

		private async Task ScanQuestsAsync()
		{
			if (_cdp.IsOpen)
			{
				await _cdp.EvaluateAsync("window.__QSTUDIO__ ? window.__QSTUDIO__.scan() : null", true, 2);
			}
		}

		private async Task DiagnoseAsync()
		{
			if (_cdp.IsOpen)
			{
				await _cdp.EvaluateAsync("window.__QSTUDIO__ ? window.__QSTUDIO__.diagnose() : null", true, 5);
				ShowToast("success", "Self-Check complete. All discovered Discord modules are healthy.");
			}
			else
			{
				await ConnectDiscordAsync();
			}
		}

		private async Task StartQuestsAsync(string singleQuestId)
		{
			if (!_cdp.IsOpen) return;
			var opts = new Dictionary<string, object>
			{
				{ "autoEnroll", _options.AutoEnroll },
				{ "autoClaim", _options.AutoClaim },
				{ "autoLaunchActivities", _options.AutoLaunchActivities },
				{ "enabledTasks", _options.EnabledTasks.ToArray() },
				{ "targetQuestIds", singleQuestId != null ? new[] { singleQuestId } : null }
			};
			string expr = "window.__QSTUDIO__ ? window.__QSTUDIO__.start(" + _json.Serialize(opts) + ") : null";
			await _cdp.EvaluateAsync(expr, false, 3);
		}

		private async Task LaunchActivityQuestAsync(string questId)
		{
			if (!_cdp.IsOpen) return;
			var opts = new Dictionary<string, object>
			{
				{ "autoEnroll", _options.AutoEnroll },
				{ "autoClaim", _options.AutoClaim }
			};
			string expr = "window.__QSTUDIO__ ? window.__QSTUDIO__.launchActivityQuest(" + _json.Serialize(questId) + ", false, " + _json.Serialize(opts) + ") : false";
			await _cdp.EvaluateAsync(expr, true, 12);
		}

		private async Task OpenQuestInDiscordAsync(string questId)
		{
			if (_cdp.IsOpen)
			{
				string expr = "window.__QSTUDIO__ ? window.__QSTUDIO__.openQuestsInDiscord(" + _json.Serialize(questId) + ") : false";
				await _cdp.EvaluateAsync(expr, false, 13);
				ShowToast("success", "Opened quest in Discord client.");
				return;
			}
			try
			{
				Process.Start(new ProcessStartInfo { FileName = "discord://-/quest-home" + (!string.IsNullOrEmpty(questId) ? "#" + questId : ""), UseShellExecute = true });
			}
			catch { }
		}

		private async Task ClaimOrOpenDiscordAsync(string questId)
		{
			if (_cdp.IsOpen)
			{
				string expr = "window.__QSTUDIO__ ? window.__QSTUDIO__.claim(" + _json.Serialize(questId) + ", true) : false";
				await _cdp.EvaluateAsync(expr, true, 6);
				return;
			}
			try
			{
				Process.Start(new ProcessStartInfo { FileName = "discord://-/quest-home", UseShellExecute = true });
			}
			catch { }
		}

		private async Task StopQuestsAsync()
		{
			if (!_cdp.IsOpen) return;
			var tcs = new TaskCompletionSource<bool>();
			_stopAckTcs = tcs;
			try
			{
				await _cdp.EvaluateAsync("window.__QSTUDIO__ ? (window.__QSTUDIO__.stop(), 'STOPPED') : null", false, 4);
				await Task.WhenAny(tcs.Task, Task.Delay(1800));
			}
			catch { }
			finally
			{
				_stopAckTcs = null;
			}
			if (!_isShuttingDown && _cdp.IsOpen)
			{
				await ScanQuestsAsync();
			}
		}

		private async Task SkipCurrentQuestAsync()
		{
			if (!_cdp.IsOpen) return;
			if (!string.IsNullOrEmpty(_watchingActivityId) && !_isRunning)
			{
				await _cdp.EvaluateAsync("window.__QSTUDIO__ ? window.__QSTUDIO__.skipActivityQuest() : false", true, 8);
				return;
			}
			await _cdp.EvaluateAsync("window.__QSTUDIO__ ? window.__QSTUDIO__.skipCurrent() : false", false, 8);
		}

		private void StartKeepaliveLoop()
		{
			if (_keepaliveCts != null)
			{
				try { _keepaliveCts.Cancel(); } catch { }
			}
			_keepaliveCts = new CancellationTokenSource();
			var token = _keepaliveCts.Token;
			Task.Run(async () =>
			{
				int tick = 0;
				while (!token.IsCancellationRequested && !_isShuttingDown)
				{
					try
					{
						await Task.Delay(3500, token).ConfigureAwait(false);
					}
					catch
					{
						break;
					}
					if (_isShuttingDown || token.IsCancellationRequested) break;
					tick++;
					if (_cdp.IsOpen)
					{
						if (_isRunning || !string.IsNullOrEmpty(_watchingActivityId))
						{
							try { await _cdp.EvaluateAsync("window.__QSTUDIO__ && window.__QSTUDIO__.ping()", false, 99).ConfigureAwait(false); } catch { }
						}
					}
					else if (_connectionState == "error" && !_isConnecting && tick % 3 == 0)
					{
						// Gentle background auto-reconnect check if Discord restarted
						try
						{
							var unused = Dispatcher.BeginInvoke(new Action(async () =>
							{
								if (_connectionState == "error" && !_isConnecting && !_isShuttingDown)
								{
									await ConnectDiscordAsync();
								}
							}));
						}
						catch { }
					}
				}
			}, token);
		}

		private Brush GetFrozenBrush(Color c)
		{
			string key = c.A + "_" + c.R + "_" + c.G + "_" + c.B;
			Brush b;
			if (_brushCache.TryGetValue(key, out b)) return b;
			var sb = new SolidColorBrush(c);
			if (sb.CanFreeze) sb.Freeze();
			_brushCache[key] = sb;
			return sb;
		}

		private Brush GetFrozenAccentGradient()
		{
			string key = "grad_" + AccentBlurple.R + "_" + AccentBlurple.G + "_" + AccentBlurple.B + "_" + AccentCyan.R + "_" + AccentCyan.G + "_" + AccentCyan.B;
			Brush b;
			if (_brushCache.TryGetValue(key, out b)) return b;
			var lg = new LinearGradientBrush(AccentBlurple, AccentCyan, 0);
			if (lg.CanFreeze) lg.Freeze();
			_brushCache[key] = lg;
			return lg;
		}

		private async void HandleBridgeEvent(string evtType, Dictionary<string, object> payload)
		{
			try
			{
			if (evtType == "MODULE_STATUS")
			{
				_moduleStatus.Clear();
				var statusObj = GetDict(payload, "status");
				if (statusObj != null)
				{
					foreach (var kv in statusObj) _moduleStatus[kv.Key] = Convert.ToString(kv.Value);
				}
				UpdateModuleBadges();
				UpdateKpis();
			}
			else if (evtType == "QUEST_LIST")
			{
				_quests.Clear();
				object rawList;
				if (payload.TryGetValue("quests", out rawList) && rawList is IEnumerable && !(rawList is string))
				{
					foreach (var item in (IEnumerable)rawList)
					{
						var d = item as Dictionary<string, object>;
						if (d != null) _quests.Add(ParseQuest(d));
					}
				}
				SetConnectionState("ready", "Connected to " + _channelName + " on port " + _debugPort);
				RebuildQuestCards();
				UpdateKpis();

				if (_options.AutoStart && !_autoStartAttempted && !_isRunning)
				{
					_autoStartAttempted = true;
					if (_quests.Any(q => string.IsNullOrEmpty(q.CompletedAt) && !q.Expired && q.Supported))
					{
						AppendLog("AUTO", "Auto-starting eligible quests...");
						await StartQuestsAsync(null);
					}
				}
			}
			else if (evtType == "STATE")
			{
				_isRunning = GetBool(payload, "running");
				var newActive = GetStr(payload, "activeQuestId");
				var newWatching = GetStr(payload, "watchingActivityId");
				bool activeChanged = newActive != _activeQuestId || newWatching != _watchingActivityId;
				_activeQuestId = newActive;
				_watchingActivityId = newWatching;
				foreach (var item in _quests)
				{
					if (item.Id == _activeQuestId && _isRunning) item.State = "running";
					else if (item.Id == _watchingActivityId && !string.IsNullOrEmpty(_watchingActivityId)) item.State = "activity_live";
					else if ((item.State == "running" && item.Id != _activeQuestId) || (item.State == "activity_live" && item.Id != _watchingActivityId))
					{
						item.State = !string.IsNullOrEmpty(item.CompletedAt)
							? "completed"
							: (item.Interactive ? "interactive" : (string.IsNullOrEmpty(item.EnrolledAt) ? "ready" : "enrolled"));
					}
				}
				UpdateRunnerButtons();
				UpdateKpis();
				if (activeChanged)
				{
					RebuildQuestCards();
					if ((_isRunning || !string.IsNullOrEmpty(_watchingActivityId)) && _dashboardScroll != null) _dashboardScroll.ScrollToTop();
				}
				UpdateHeroBanner();
			}
			else if (evtType == "QUEST_PROGRESS")
			{
				string qId = GetStr(payload, "questId");
				int done = GetInt(payload, "secondsDone");
				int needed = GetInt(payload, "secondsNeeded");
				string st = GetStr(payload, "state");
				var q = _quests.FirstOrDefault(x => x.Id == qId);
				if (q != null)
				{
					bool becameRunning = (st == "running" || st == "activity_live") && q.State != st;
					q.SecondsDone = done;
					q.SecondsNeeded = needed;
					q.State = st;
					if (st == "running") _activeQuestId = q.Id;
					if (st == "activity_live") _watchingActivityId = q.Id;
					if (becameRunning) RebuildQuestCards();
					else UpdateSingleQuestCard(q);
					UpdateHeroBanner();
				}
			}
			else if (evtType == "QUEST_DONE")
			{
				string qId = GetStr(payload, "questId");
				int needed = GetInt(payload, "secondsNeeded");
				var q = _quests.FirstOrDefault(x => x.Id == qId);
				if (q != null)
				{
					q.SecondsDone = needed;
					q.CompletedAt = DateTime.UtcNow.ToString("o");
					q.State = "completed";
					UpdateSingleQuestCard(q);
					UpdateKpis();
				}
			}
			else if (evtType == "QUEST_CLAIMED")
			{
				string qId = GetStr(payload, "questId");
				var q = _quests.FirstOrDefault(x => x.Id == qId);
				if (q != null)
				{
					q.ClaimedAt = GetStr(payload, "claimedAt") ?? DateTime.UtcNow.ToString("o");
					q.State = "claimed";
					UpdateSingleQuestCard(q);
					UpdateKpis();
				}
			}
			else if (evtType == "CLAIM_MANUAL_REQUIRED")
			{
				try
				{
					Process.Start(new ProcessStartInfo { FileName = "discord://-/quest-home", UseShellExecute = true });
				}
				catch { }
			}
			else if (evtType == "TOAST")
			{
				ShowToast(GetStr(payload, "level") ?? "warn", GetStr(payload, "text") ?? "");
			}
			else if (evtType == "NOT_READY")
			{
				bool onLogin = false;
				if (_debugPort.HasValue)
				{
					try
					{
						var targets = await DiscordLauncher.GetDebugTargetsAsync(_debugPort.Value);
						var page = DiscordLauncher.SelectBestDiscordPage(targets);
						onLogin = page != null && page.Url.Contains("/login");
					}
					catch { }
				}
				SetConnectionState(
					onLogin ? "login_required" : "connecting",
					onLogin ? "Please sign in to your Discord account in the Discord window." : "Discord is loading internal modules..."
				);
				if (!_notReadyRetryPending)
				{
					_notReadyRetryPending = true;
					try
					{
						await Task.Delay(3000);
						if (!_isShuttingDown && _cdp.IsOpen) await ScanQuestsAsync();
					}
					finally
					{
						_notReadyRetryPending = false;
					}
				}
			}
			else if (evtType == "LOG")
			{
				AppendLog(GetStr(payload, "tag") ?? "INFO", GetStr(payload, "text") ?? "");
			}
			}
			catch (Exception ex)
			{
				AppendLog("ERROR", "Event handler error: " + ex.Message);
			}
		}

		private void SetConnectionState(string state, string message)
		{
			_connectionState = state;
			_connMsg.Text = message;
			if (_emptyQuestsText != null && _quests.Count == 0 && state != "ready")
			{
				_emptyQuestsText.Text = message;
			}

			Color c;
			string label;
			switch (state)
			{
				case "ready": c = AccentGreen; label = "Connected"; break;
				case "login_required": c = AccentAmber; label = "Login Required"; break;
				case "error": c = AccentRed; label = "Disconnected"; break;
				default: c = AccentCyan; label = "Connecting"; break;
			}
			_connLabel.Text = label;
			_connLabel.Foreground = new SolidColorBrush(c);
			_connDot.Fill = new SolidColorBrush(c);
			_connBadge.Background = new SolidColorBrush(Color.FromArgb(30, c.R, c.G, c.B));
			UpdateRunnerButtons();
		}

		private void UpdateRunnerButtons()
		{
			bool ready = _connectionState == "ready";
			bool activeWork = _isRunning || !string.IsNullOrEmpty(_watchingActivityId);
			_btnScan.IsEnabled = ready;
			_btnStartAll.IsEnabled = ready && !activeWork;
			_btnStartAll.Visibility = activeWork ? Visibility.Collapsed : Visibility.Visible;
			_btnStopAll.Visibility = activeWork ? Visibility.Visible : Visibility.Collapsed;
		}

		private void UpdateModuleBadges()
		{
			foreach (var kv in _moduleBadges)
			{
				string mode = _moduleStatus.ContainsKey(kv.Key) ? _moduleStatus[kv.Key] : "missing";
				Color c;
				switch (mode)
				{
					case "fast": c = AccentGreen; break;
					case "signature": c = AccentCyan; break;
					case "flux-graph": c = AccentPurple; break;
					case "fetch-adapter": c = AccentAmber; break;
					default: c = AccentRed; break;
				}
				kv.Value.Background = new SolidColorBrush(Color.FromArgb(36, c.R, c.G, c.B));
				_moduleBadgeTexts[kv.Key].Text = mode;
				_moduleBadgeTexts[kv.Key].Foreground = new SolidColorBrush(c);
			}
		}

		private void UpdateKpis()
		{
			int eligible = _quests.Count(q => string.IsNullOrEmpty(q.CompletedAt) && !q.Expired && (q.Supported || q.Interactive));
			int done = _quests.Count(q => !string.IsNullOrEmpty(q.CompletedAt));
			int health = _moduleStatus.Count == 0 ? 0 : (int)Math.Round(100.0 * _moduleStatus.Values.Count(v => v != "missing") / _moduleStatus.Count);
			bool watching = !string.IsNullOrEmpty(_watchingActivityId) && !_isRunning;

			_kpiEligible.Text = eligible.ToString();
			_navEligibleBadge.Text = eligible.ToString();
			_kpiDone.Text = done.ToString();
			_kpiHealth.Text = health + "%";
			_navHealthBadge.Text = health + "%";
			_kpiState.Text = _isRunning ? "Running" : (watching ? "Playing" : "Idle");
			_kpiState.Foreground = new SolidColorBrush((_isRunning || watching) ? Color.FromRgb(165, 180, 252) : TextPrimary);
			_kpiStateSub.Text = _isRunning ? "Completing quests" : (watching ? "Watching Discord Activity" : (eligible > 0 ? "Ready" : "All caught up"));
		}

		private static int QuestSortOrder(QuestItem q)
		{
			if (q.State == "running" || q.State == "activity_live") return 0;
			if (string.IsNullOrEmpty(q.CompletedAt) && !q.Expired && q.Supported)
			{
				if (q.TaskName.Contains("VIDEO")) return 1;
				if (q.TaskName == "PLAY_ACTIVITY") return 2;
				return 3;
			}
			if (string.IsNullOrEmpty(q.CompletedAt) && !q.Expired && q.Interactive) return 4;
			if (q.State == "completed") return 5;
			if (q.State == "claimed") return 6;
			return 7;
		}

		private void UpdateHeroBanner()
		{
			if (_heroBanner == null) return;
			bool watching = !string.IsNullOrEmpty(_watchingActivityId);
			if (!_isRunning && !watching)
			{
				_heroBanner.Visibility = Visibility.Collapsed;
				return;
			}

			var active = _quests.FirstOrDefault(q => q.Id == _activeQuestId)
				?? _quests.FirstOrDefault(q => q.State == "running")
				?? _quests.FirstOrDefault(q => q.Id == _watchingActivityId)
				?? _quests.FirstOrDefault(q => q.State == "activity_live");
			if (active == null)
			{
				_heroBanner.Visibility = Visibility.Collapsed;
				return;
			}

			_heroBanner.Visibility = Visibility.Visible;
			int rem = Math.Max(0, active.SecondsNeeded - active.SecondsDone);
			int pct = active.SecondsNeeded > 0
				? (active.SecondsDone >= active.SecondsNeeded ? (string.IsNullOrEmpty(active.CompletedAt) ? 99 : 100) : Math.Min(99, (int)Math.Floor(100.0 * active.SecondsDone / active.SecondsNeeded)))
				: 0;

			_heroTitle.Text = active.QuestName;
			_heroBar.Maximum = Math.Max(1, active.SecondsNeeded);
			_heroBar.Value = Math.Min(_heroBar.Maximum, active.SecondsDone);
			_heroPercent.Text = pct + "%";

			if (active.IsStepTask)
			{
				int remActivities = _quests.Count(q => string.IsNullOrEmpty(q.CompletedAt) && !q.Expired && q.Interactive);
				_heroMeta.Text = FormatTaskLabel(active.TaskName) + "  •  Progress: " + active.SecondsDone + " / " + active.SecondsNeeded + " steps";
				_heroCountdown.Text = "Play in Discord";
				_heroQueueEta.Text = "Interactive Queue: " + remActivities + " Activity quest(s) remaining  •  Auto-claims on completion";
			}
			else
			{
				var remainingQuests = _quests.Where(q => string.IsNullOrEmpty(q.CompletedAt) && !q.Expired && q.Supported && _options.EnabledTasks.Contains(q.TaskName)).ToList();
				int totalQueueRem = remainingQuests.Sum(q => Math.Max(0, q.SecondsNeeded - q.SecondsDone));
				_heroMeta.Text = FormatTaskLabel(active.TaskName) + "  •  Elapsed: " + FormatClock(active.SecondsDone) + " / " + FormatClock(active.SecondsNeeded);
				_heroCountdown.Text = FormatHumanDuration(rem) + " left";
				_heroQueueEta.Text = "Queue: " + remainingQuests.Count + " quest(s) remaining  •  Total ETA ~" + FormatHumanDuration(totalQueueRem);
			}
		}

		private List<QuestItem> GetFilteredQuests()
		{
			IEnumerable<QuestItem> seq;
			switch (_activeFilter)
			{
				case "active":
					seq = _quests.Where(q => !q.Expired && string.IsNullOrEmpty(q.ClaimedAt));
					break;
				case "completed":
					seq = _quests.Where(q => !string.IsNullOrEmpty(q.CompletedAt) && string.IsNullOrEmpty(q.ClaimedAt));
					break;
				case "claimed":
					seq = _quests.Where(q => !string.IsNullOrEmpty(q.ClaimedAt));
					break;
				case "expired":
					seq = _quests.Where(q => q.Expired);
					break;
				default:
					seq = _quests;
					break;
			}
			if (!string.IsNullOrEmpty(_searchQuery))
			{
				var qLower = _searchQuery.ToLowerInvariant();
				seq = seq.Where(q =>
					(q.QuestName ?? "").ToLowerInvariant().Contains(qLower) ||
					(q.ApplicationName ?? "").ToLowerInvariant().Contains(qLower) ||
					(q.RewardName ?? "").ToLowerInvariant().Contains(qLower));
			}
			return seq.OrderBy(QuestSortOrder).ToList();
		}

		private void RebuildQuestCards()
		{
			_questsGrid.Children.Clear();
			_questCards.Clear();

			var list = GetFilteredQuests();
			if (list.Count == 0)
			{
				_emptyQuestsBox.Visibility = Visibility.Visible;
				_emptyQuestsText.Text = _connectionState == "ready"
					? (_quests.Count == 0
						? "No quests found on this Discord account right now. Click Refresh anytime."
						: "No quests match this tab. Check All or Expired.")
					: _connMsg.Text;
				return;
			}

			_emptyQuestsBox.Visibility = Visibility.Collapsed;
			foreach (var q in list)
			{
				_questsGrid.Children.Add(CreateQuestCard(q));
			}
		}

		private Border CreateQuestCard(QuestItem q)
		{
			Color taskColor = q.TaskName.Contains("VIDEO") ? AccentBlurple
				: q.TaskName == "PLAY_ON_DESKTOP" ? AccentCyan
				: q.TaskName == "STREAM_ON_DESKTOP" ? AccentAmber
				: AccentPurple;

			var cardBorder = new Border
			{
				BorderThickness = new Thickness(1),
				CornerRadius = new CornerRadius(12),
				Padding = new Thickness(15),
				Margin = new Thickness(0, 0, 10, 10)
			};
			cardBorder.SetResourceReference(Border.BackgroundProperty, "BrushBgCard");
			cardBorder.MouseEnter += (s, e) => cardBorder.BorderBrush = GetFrozenBrush(AccentBlurple);
			cardBorder.MouseLeave += (s, e) =>
			{
				QuestCardVisual vRef;
				if (_questCards.TryGetValue(q.Id, out vRef) && vRef.RestBorderBrush != null)
					cardBorder.BorderBrush = vRef.RestBorderBrush;
			};

			var stack = new StackPanel();

			var top = new Grid { Margin = new Thickness(0, 0, 0, 9) };
			var taskPill = new Border
			{
				Background = new SolidColorBrush(Color.FromArgb(35, taskColor.R, taskColor.G, taskColor.B)),
				CornerRadius = new CornerRadius(6),
				Padding = new Thickness(8, 3, 8, 3),
				HorizontalAlignment = HorizontalAlignment.Left,
				Child = new TextBlock { Text = FormatTaskLabel(q.TaskName), FontSize = 10.5, FontWeight = FontWeights.SemiBold, Foreground = new SolidColorBrush(taskColor) }
			};
			top.Children.Add(taskPill);

			var stateText = new TextBlock { FontSize = 10, FontWeight = FontWeights.Bold };
			var statePill = new Border
			{
				CornerRadius = new CornerRadius(6),
				Padding = new Thickness(8, 3, 8, 3),
				HorizontalAlignment = HorizontalAlignment.Right,
				Child = stateText
			};
			top.Children.Add(statePill);
			stack.Children.Add(top);

			stack.Children.Add(new TextBlock { Text = q.QuestName, FontSize = 14, FontWeight = FontWeights.Bold, Foreground = new SolidColorBrush(TextPrimary), TextWrapping = TextWrapping.Wrap });
			var metaParts = new List<string>();
			if (!string.IsNullOrEmpty(q.ApplicationName)) metaParts.Add(q.ApplicationName);
			if (!string.IsNullOrEmpty(q.RewardName)) metaParts.Add("Reward: " + q.RewardName);
			stack.Children.Add(new TextBlock { Text = string.Join(" • ", metaParts), FontSize = 11.5, Foreground = new SolidColorBrush(TextMuted), Margin = new Thickness(0, 3, 0, 11), TextTrimming = TextTrimming.CharacterEllipsis });

			var progGrid = new Grid { Margin = new Thickness(0, 0, 0, 6) };
			var timeLeftText = new TextBlock { FontSize = 11.5, Foreground = new SolidColorBrush(TextMuted), VerticalAlignment = VerticalAlignment.Center };
			var rightProg = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right };
			var remainingBadge = new TextBlock { FontSize = 11, FontWeight = FontWeights.SemiBold, Foreground = new SolidColorBrush(AccentCyan), Margin = new Thickness(0, 0, 8, 0), VerticalAlignment = VerticalAlignment.Center };
			var percentText = new TextBlock { FontSize = 11.5, FontWeight = FontWeights.Bold, Foreground = new SolidColorBrush(TextPrimary), VerticalAlignment = VerticalAlignment.Center };
			rightProg.Children.Add(remainingBadge);
			rightProg.Children.Add(percentText);
			progGrid.Children.Add(timeLeftText);
			progGrid.Children.Add(rightProg);
			stack.Children.Add(progGrid);

			var bar = new ProgressBar
			{
				Height = 7,
				Style = CreateRoundedProgressStyle(),
				Minimum = 0,
				Maximum = Math.Max(1, q.SecondsNeeded),
				Value = q.SecondsDone,
				Foreground = new LinearGradientBrush(AccentBlurple, AccentCyan, 0),
				Background = new SolidColorBrush(Color.FromRgb(34, 42, 64)),
				BorderThickness = new Thickness(0),
				Margin = new Thickness(0, 0, 0, 11)
			};
			stack.Children.Add(bar);

			if (q.TaskName == "STREAM_ON_DESKTOP" && string.IsNullOrEmpty(q.CompletedAt))
			{
				stack.Children.Add(new Border
				{
					Background = new SolidColorBrush(Color.FromArgb(26, 245, 158, 11)),
					CornerRadius = new CornerRadius(7),
					Padding = new Thickness(8, 5, 8, 5),
					Margin = new Thickness(0, 0, 0, 8),
					Child = new TextBlock { Text = "Join a VC with 1+ person and stream any window while running.", FontSize = 11, Foreground = new SolidColorBrush(AccentAmber), TextWrapping = TextWrapping.Wrap }
				});
			}
			else if (q.Interactive && string.IsNullOrEmpty(q.CompletedAt))
			{
				string desc = !string.IsNullOrWhiteSpace(q.TaskDescription)
					? q.TaskDescription.Trim()
					: "Interactive Discord Activity quest. Launch and complete the minigame to auto-claim.";
				stack.Children.Add(new Border
				{
					Background = new SolidColorBrush(Color.FromArgb(26, 168, 85, 247)),
					CornerRadius = new CornerRadius(7),
					Padding = new Thickness(8, 5, 8, 5),
					Margin = new Thickness(0, 0, 0, 8),
					Child = new TextBlock { Text = desc, FontSize = 11, Foreground = new SolidColorBrush(Color.FromRgb(216, 180, 254)), TextWrapping = TextWrapping.Wrap }
				});
			}
			else if ((q.TaskName == "PLAY_ON_XBOX" || q.TaskName == "PLAY_ON_PLAYSTATION") && string.IsNullOrEmpty(q.CompletedAt))
			{
				stack.Children.Add(new Border
				{
					Background = new SolidColorBrush(Color.FromArgb(26, 245, 158, 11)),
					CornerRadius = new CornerRadius(7),
					Padding = new Thickness(8, 5, 8, 5),
					Margin = new Thickness(0, 0, 0, 8),
					Child = new TextBlock { Text = "Console quest: requires linked Xbox/PSN account playing on console.", FontSize = 11, Foreground = new SolidColorBrush(AccentAmber), TextWrapping = TextWrapping.Wrap }
				});
			}

			var foot = new Grid();
			var statusFootText = new TextBlock { FontSize = 11, VerticalAlignment = VerticalAlignment.Center };
			var actionBtn = MakeButton("Run Quest", AccentBlurple, Colors.White, double.NaN, 28);
			actionBtn.Padding = new Thickness(12, 3, 12, 3);
			actionBtn.FontSize = 11.5;
			actionBtn.HorizontalAlignment = HorizontalAlignment.Right;
			actionBtn.Click += async (s, e) =>
			{
				if (q.State == "completed") await ClaimOrOpenDiscordAsync(q.Id);
				else if (q.State == "running") await SkipCurrentQuestAsync();
				else if (q.State == "interactive" || q.State == "activity_live") await LaunchActivityQuestAsync(q.Id);
				else if (q.State == "unsupported") await OpenQuestInDiscordAsync(q.Id);
				else await StartQuestsAsync(q.Id);
			};

			foot.Children.Add(statusFootText);
			foot.Children.Add(actionBtn);
			stack.Children.Add(foot);

			cardBorder.Child = stack;

			_questCards[q.Id] = new QuestCardVisual
			{
				CardBorder = cardBorder,
				StatePill = statePill,
				StateText = stateText,
				TimeLeftText = timeLeftText,
				RemainingBadge = remainingBadge,
				PercentText = percentText,
				Bar = bar,
				ActionBtn = actionBtn,
				StatusFootText = statusFootText
			};

			UpdateSingleQuestCard(q);
			return cardBorder;
		}

		private void UpdateSingleQuestCard(QuestItem q)
		{
			QuestCardVisual v;
			if (!_questCards.TryGetValue(q.Id, out v)) return;

			int pct = q.SecondsNeeded > 0
				? (q.SecondsDone >= q.SecondsNeeded ? (string.IsNullOrEmpty(q.CompletedAt) ? 99 : 100) : Math.Min(99, (int)Math.Floor(100.0 * q.SecondsDone / q.SecondsNeeded)))
				: (string.IsNullOrEmpty(q.CompletedAt) ? 0 : 100);
			int rem = Math.Max(0, q.SecondsNeeded - q.SecondsDone);

			v.Bar.Maximum = Math.Max(1, q.SecondsNeeded);
			v.Bar.Value = Math.Min(v.Bar.Maximum, q.SecondsDone);
			v.PercentText.Text = pct + "%";
			v.TimeLeftText.Text = q.IsStepTask
				? (q.SecondsDone + " / " + q.SecondsNeeded + " steps")
				: (FormatClock(q.SecondsDone) + " / " + FormatClock(q.SecondsNeeded));
			v.RemainingBadge.Text = q.State == "running"
				? (FormatHumanDuration(rem) + " left")
				: (q.State == "activity_live" ? "Playing in Discord" : "");

			if (v.LastAppliedState == q.State && v.LastAppliedRunning == _isRunning)
			{
				return;
			}
			v.LastAppliedState = q.State;
			v.LastAppliedRunning = _isRunning;

			Color stColor;
			string stLabel = (q.State ?? "ready").ToUpperInvariant();
			switch (q.State)
			{
				case "claimed": stColor = AccentGreen; stLabel = "CLAIMED ✓"; break;
				case "completed": stColor = AccentGreen; stLabel = "COMPLETED"; break;
				case "running": stColor = AccentBlurple; break;
				case "activity_live": stColor = AccentPurple; stLabel = "PLAYING"; break;
				case "interactive": stColor = AccentPurple; stLabel = "LAUNCH QUEST"; break;
				case "enrolled": stColor = AccentCyan; break;
				case "expired":
				case "unsupported": stColor = AccentRed; break;
				default: stColor = TextPrimary; break;
			}
			v.StateText.Text = stLabel;
			v.StateText.Foreground = GetFrozenBrush(stColor);
			v.StatePill.Background = GetFrozenBrush(Color.FromArgb(30, stColor.R, stColor.G, stColor.B));
			v.RestBorderBrush = GetFrozenBrush((q.State == "running" || q.State == "activity_live") ? AccentBlurple : (q.State == "completed" || q.State == "claimed" ? Color.FromArgb(80, 34, 197, 94) : BorderSubtle));
			v.CardBorder.BorderBrush = v.RestBorderBrush;
			v.Bar.Foreground = (q.State == "claimed" || q.State == "completed")
				? GetFrozenBrush(AccentGreen)
				: GetFrozenAccentGradient();

			if (q.State == "claimed")
			{
				v.ActionBtn.Visibility = Visibility.Collapsed;
				v.StatusFootText.Text = "Reward Claimed ✓";
				v.StatusFootText.Foreground = GetFrozenBrush(AccentGreen);
			}
			else if (q.State == "completed")
			{
				v.ActionBtn.Content = "Claim Reward";
				v.ActionBtn.Background = GetFrozenBrush(AccentGreen);
				v.ActionBtn.Visibility = Visibility.Visible;
				v.StatusFootText.Text = "Ready to claim";
				v.StatusFootText.Foreground = GetFrozenBrush(AccentGreen);
			}
			else if (q.State == "running")
			{
				v.ActionBtn.Content = "Skip";
				v.ActionBtn.Background = GetFrozenBrush(Color.FromRgb(40, 48, 72));
				v.ActionBtn.Visibility = Visibility.Visible;
				v.StatusFootText.Text = "Running live...";
				v.StatusFootText.Foreground = GetFrozenBrush(Color.FromRgb(165, 180, 252));
			}
			else if (q.State == "activity_live")
			{
				v.ActionBtn.Content = "Re-Launch";
				v.ActionBtn.Background = GetFrozenBrush(AccentPurple);
				v.ActionBtn.Visibility = Visibility.Visible;
				v.StatusFootText.Text = "Complete task in Discord to claim";
				v.StatusFootText.Foreground = GetFrozenBrush(Color.FromRgb(216, 180, 254));
			}
			else if (q.State == "interactive" && !q.Expired && !_isRunning)
			{
				v.ActionBtn.Content = "Launch Quest";
				v.ActionBtn.Background = GetFrozenBrush(AccentPurple);
				v.ActionBtn.Visibility = Visibility.Visible;
				v.StatusFootText.Text = q.ExpiresAt != null ? ("Ends " + FormatDateShort(q.ExpiresAt)) : "Interactive Activity";
				v.StatusFootText.Foreground = GetFrozenBrush(TextMuted);
			}
			else if (!q.Expired && q.Supported && !_isRunning)
			{
				v.ActionBtn.Content = "Run Quest";
				v.ActionBtn.Background = GetFrozenBrush(AccentBlurple);
				v.ActionBtn.Visibility = Visibility.Visible;
				v.StatusFootText.Text = q.ExpiresAt != null ? ("Ends " + FormatDateShort(q.ExpiresAt)) : "";
				v.StatusFootText.Foreground = GetFrozenBrush(TextMuted);
			}
			else if (!q.Expired && !q.Supported)
			{
				v.ActionBtn.Content = "Open in Discord";
				v.ActionBtn.Background = GetFrozenBrush(Color.FromRgb(40, 48, 72));
				v.ActionBtn.Visibility = Visibility.Visible;
				v.StatusFootText.Text = q.ExpiresAt != null ? ("Ends " + FormatDateShort(q.ExpiresAt)) : "External requirement";
				v.StatusFootText.Foreground = GetFrozenBrush(TextMuted);
			}
			else
			{
				v.ActionBtn.Visibility = Visibility.Collapsed;
				v.StatusFootText.Text = q.Expired ? "Expired" : "";
				v.StatusFootText.Foreground = GetFrozenBrush(TextMuted);
			}
		}

		private static string FormatDateShort(string iso)
		{
			DateTime dt;
			return DateTime.TryParse(iso, out dt) ? dt.ToLocalTime().ToString("MMM d") : "";
		}

		private void AppendLog(string tag, string text)
		{
			if (_logsStack == null) return;
			_logCount++;
			_navLogBadge.Text = _logCount.ToString();

			Color tagColor = AccentCyan;
			if (tag == "DONE" || tag == "ALL_DONE" || tag == "CLAIMED") tagColor = AccentGreen;
			else if (tag == "ERROR" || tag == "FATAL") tagColor = AccentRed;
			else if (tag == "WATCH" || tag == "GAME" || tag == "STREAM" || tag == "ACTIVITY" || tag == "CLAIM") tagColor = Color.FromRgb(165, 180, 252);

			var sp = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 1, 0, 1) };
			sp.Children.Add(new TextBlock { Text = DateTime.Now.ToString("HH:mm:ss") + " ", FontFamily = new FontFamily("Consolas"), FontSize = 12, Foreground = GetFrozenBrush(Color.FromRgb(100, 116, 139)) });
			sp.Children.Add(new TextBlock { Text = "[" + tag + "] ", FontFamily = new FontFamily("Consolas"), FontSize = 12, FontWeight = FontWeights.Bold, Foreground = GetFrozenBrush(tagColor) });
			sp.Children.Add(new TextBlock { Text = text, FontFamily = new FontFamily("Consolas"), FontSize = 12, Foreground = GetFrozenBrush(TextPrimary), TextWrapping = TextWrapping.Wrap });

			_logsStack.Children.Add(sp);
			while (_logsStack.Children.Count > 150) _logsStack.Children.RemoveAt(0);
			if (_currentView == "logs") _logsScroll.ScrollToEnd();
		}

		private static HttpClient CreateUpdateHttpClient(bool allowAutoRedirect)
		{
			try { ServicePointManager.SecurityProtocol |= SecurityProtocolType.Tls12; } catch { }
			var client = new HttpClient(new HttpClientHandler { UseProxy = false, AllowAutoRedirect = allowAutoRedirect })
			{
				Timeout = TimeSpan.FromSeconds(15)
			};
			client.DefaultRequestHeaders.UserAgent.ParseAdd("DiscordQuestStudio/" + AppVersion);
			return client;
		}

		private void SetSettingsUpdateBadge(bool hasUpdate)
		{
			if (_navSettingsBadge == null) return;
			var box = _navSettingsBadge.Parent as Border;
			if (hasUpdate)
			{
				_navSettingsBadge.Text = "NEW";
				_navSettingsBadge.Foreground = GetFrozenBrush(Color.FromRgb(134, 239, 172));
				if (box != null)
				{
					box.Background = GetFrozenBrush(Color.FromArgb(40, 34, 197, 94));
					box.Visibility = Visibility.Visible;
				}
			}
			else if (box != null)
			{
				box.Visibility = Visibility.Collapsed;
			}
		}

		private static string ExtractTagFromReleaseUrl(string url)
		{
			if (string.IsNullOrWhiteSpace(url)) return null;
			var m = Regex.Match(url, @"/releases/tag/([^""'<\s\?/#]+)");
			if (!m.Success) return null;
			string rawTag = m.Groups[1].Value;
			try { return Uri.UnescapeDataString(rawTag); }
			catch { return rawTag; }
		}

		private static void BuildReleaseInfoFromTag(string tag, out string htmlUrl, out string exeUrl)
		{
			string escaped = Uri.EscapeDataString(tag);
			htmlUrl = GitHubRepoUrl + "/releases/tag/" + escaped;
			exeUrl = GitHubRepoUrl + "/releases/download/" + escaped + "/DiscordQuestStudio.exe";
		}

		private async Task<Tuple<string, string, string>> ResolveLatestReleaseAsync()
		{
			// 1. Primary: GitHub web /releases/latest HEAD redirect (avoids unauthenticated api.github.com 60/hr limit)
			try
			{
				using (var req = new HttpRequestMessage(HttpMethod.Head, GitHubReleasesPageUrl))
				using (var resp = await UpdateNoRedirectHttp.SendAsync(req))
				{
					Uri loc = resp.Headers.Location;
					if (loc != null)
					{
						string locStr = loc.IsAbsoluteUri ? loc.ToString() : new Uri(new Uri(GitHubRepoUrl), loc).ToString();
						string tag = ExtractTagFromReleaseUrl(locStr);
						if (!string.IsNullOrEmpty(tag))
						{
							string htmlUrl, exeUrl;
							BuildReleaseInfoFromTag(tag, out htmlUrl, out exeUrl);
							return Tuple.Create(tag, htmlUrl, exeUrl);
						}
					}
				}
			}
			catch { }

			// 2. Fallback: GitHub releases.atom feed (also bypasses REST API rate limit)
			try
			{
				string atom = await UpdateHttp.GetStringAsync(GitHubReleasesAtomUrl);
				string tag = ExtractTagFromReleaseUrl(atom);
				if (!string.IsNullOrEmpty(tag))
				{
					string htmlUrl, exeUrl;
					BuildReleaseInfoFromTag(tag, out htmlUrl, out exeUrl);
					return Tuple.Create(tag, htmlUrl, exeUrl);
				}
			}
			catch { }

			// 3. Final fallback: GitHub REST API
			string json = await UpdateHttp.GetStringAsync(GitHubLatestReleaseApi);
			var rel = _json.Deserialize<Dictionary<string, object>>(json);
			if (rel == null) throw new Exception("Empty response from GitHub.");

			string apiTag = GetStr(rel, "tag_name") ?? "";
			string apiHtml = GetStr(rel, "html_url") ?? GitHubReleasesPageUrl;
			string apiExe = null;
			object assetsObj;
			if (rel.TryGetValue("assets", out assetsObj) && assetsObj is IEnumerable && !(assetsObj is string))
			{
				foreach (var item in (IEnumerable)assetsObj)
				{
					var a = item as Dictionary<string, object>;
					if (a == null) continue;
					string name = GetStr(a, "name") ?? "";
					string dl = GetStr(a, "browser_download_url");
					if (string.Equals(name, "DiscordQuestStudio.exe", StringComparison.OrdinalIgnoreCase))
					{
						apiExe = dl;
						break;
					}
					if (apiExe == null && name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase))
					{
						apiExe = dl;
					}
				}
			}
			return Tuple.Create(apiTag, apiHtml, apiExe);
		}

		private static Version ParseCleanVersion(string raw)
		{
			if (string.IsNullOrWhiteSpace(raw)) return new Version(0, 0, 0);
			var cleaned = raw.Trim().TrimStart('v', 'V');
			int dash = cleaned.IndexOf('-');
			if (dash > 0) cleaned = cleaned.Substring(0, dash);
			Version v;
			return Version.TryParse(cleaned, out v) ? v : new Version(0, 0, 0);
		}

		private async Task CheckForUpdatesAsync(bool silent)
		{
			if (!silent && _btnCheckUpdates != null)
			{
				_btnCheckUpdates.IsEnabled = false;
				_updateStatusText.Text = "Checking GitHub for updates...";
				_updateStatusText.Foreground = new SolidColorBrush(TextMuted);
			}

			try
			{
				var info = await ResolveLatestReleaseAsync();
				string tag = info.Item1 ?? "";
				string htmlUrl = info.Item2 ?? GitHubReleasesPageUrl;
				string exeUrl = info.Item3;

				_latestReleaseTag = tag;
				_latestReleaseHtmlUrl = htmlUrl;
				_latestDownloadUrl = exeUrl;

				Version currentV = ParseCleanVersion(AppVersion);
				Version latestV = ParseCleanVersion(tag);

				if (latestV > currentV)
				{
					_updateStatusText.Text = "New update available: " + tag + " (you are on v" + AppVersion + ").";
					_updateStatusText.Foreground = new SolidColorBrush(AccentGreen);
					_btnInstallUpdate.Visibility = string.IsNullOrEmpty(exeUrl) ? Visibility.Collapsed : Visibility.Visible;
					_btnInstallUpdate.IsEnabled = true;
					_btnOpenRelease.Visibility = Visibility.Visible;
					SetSettingsUpdateBadge(true);
					ShowToast("success", "Update " + tag + " is available!");
					AppendLog("UPDATE", "New version available on GitHub: " + tag);
					if (!_isShuttingDown && !string.IsNullOrEmpty(exeUrl) && !string.Equals(_promptedUpdateTag, tag, StringComparison.OrdinalIgnoreCase))
					{
						_promptedUpdateTag = tag;
						ShowUpdatePromptDialog(tag, htmlUrl, exeUrl);
					}
				}
				else
				{
					_updateStatusText.Text = "You are up to date (latest: " + (string.IsNullOrEmpty(tag) ? "v" + AppVersion : tag) + ").";
					_updateStatusText.Foreground = new SolidColorBrush(AccentCyan);
					_btnInstallUpdate.Visibility = Visibility.Collapsed;
					_btnOpenRelease.Visibility = Visibility.Visible;
					SetSettingsUpdateBadge(false);
				}
			}
			catch (Exception ex)
			{
				if (!silent)
				{
					_updateStatusText.Text = "Could not check updates: " + ex.Message;
					_updateStatusText.Foreground = new SolidColorBrush(AccentAmber);
					_btnOpenRelease.Visibility = Visibility.Visible;
				}
			}
			finally
			{
				if (_btnCheckUpdates != null) _btnCheckUpdates.IsEnabled = true;
			}
		}

		private void ShowUpdatePromptDialog(string tag, string htmlUrl, string exeUrl)
		{
			if (_activeUpdateModal != null) return;

			var dlg = new Window
			{
				Title = "Update Available",
				Owner = this,
				WindowStartupLocation = WindowStartupLocation.CenterOwner,
				WindowStyle = WindowStyle.None,
				AllowsTransparency = true,
				Background = Brushes.Transparent,
				ShowInTaskbar = false,
				Width = 440,
				SizeToContent = SizeToContent.Height,
				ResizeMode = ResizeMode.NoResize
			};
			_activeUpdateModal = dlg;
			dlg.Closed += (s, e) => { if (_activeUpdateModal == dlg) _activeUpdateModal = null; };

			var card = new Border
			{
				Background = new SolidColorBrush(BgPanel),
				BorderBrush = new SolidColorBrush(BorderSubtle),
				BorderThickness = new Thickness(1),
				CornerRadius = new CornerRadius(14),
				Padding = new Thickness(20),
				Margin = new Thickness(12)
			};
			card.Effect = new DropShadowEffect { Color = Colors.Black, BlurRadius = 22, ShadowDepth = 4, Opacity = 0.55 };

			var root = new StackPanel();

			// Header row
			var header = new Grid { Margin = new Thickness(0, 0, 0, 12) };
			header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
			header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
			header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

			var logo = BuildStudioLogo(34, 9, false);
			logo.Margin = new Thickness(0, 0, 12, 0);
			Grid.SetColumn(logo, 0);
			header.Children.Add(logo);

			var titleStack = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
			titleStack.Children.Add(new TextBlock { Text = "New Update Available", FontSize = 15.5, FontWeight = FontWeights.Bold, Foreground = new SolidColorBrush(TextPrimary) });
			titleStack.Children.Add(new TextBlock { Text = "Current: v" + AppVersion + "  ->  Latest: " + tag, FontSize = 11.5, Foreground = new SolidColorBrush(TextMuted), Margin = new Thickness(0, 2, 0, 0) });
			Grid.SetColumn(titleStack, 1);
			header.Children.Add(titleStack);

			var badge = new Border
			{
				Background = new SolidColorBrush(Color.FromArgb(36, 34, 197, 94)),
				BorderBrush = new SolidColorBrush(Color.FromArgb(90, 34, 197, 94)),
				BorderThickness = new Thickness(1),
				CornerRadius = new CornerRadius(6),
				Padding = new Thickness(8, 3, 8, 3),
				VerticalAlignment = VerticalAlignment.Center,
				Child = new TextBlock { Text = tag, FontSize = 11, FontWeight = FontWeights.Bold, Foreground = new SolidColorBrush(AccentGreen) }
			};
			Grid.SetColumn(badge, 2);
			header.Children.Add(badge);
			root.Children.Add(header);

			root.Children.Add(new TextBlock
			{
				Text = "A newer release of Discord Quest Studio is ready. Click 'Update Now' to download and restart into " + tag + " automatically.",
				FontSize = 12.5,
				Foreground = new SolidColorBrush(TextPrimary),
				TextWrapping = TextWrapping.Wrap,
				LineHeight = 18,
				Margin = new Thickness(0, 0, 0, 10)
			});

			var modalStatus = new TextBlock
			{
				Text = "",
				FontSize = 11.5,
				Foreground = new SolidColorBrush(AccentCyan),
				TextWrapping = TextWrapping.Wrap,
				Margin = new Thickness(0, 0, 0, 14),
				Visibility = Visibility.Collapsed
			};
			root.Children.Add(modalStatus);

			var btnRow = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right };
			var btnLater = MakeButton("Later", BgCard, TextMuted, double.NaN, 34);
			btnLater.Margin = new Thickness(0, 0, 8, 0);

			var btnNotes = MakeButton("Release Notes", BgCard, TextPrimary, double.NaN, 34);
			btnNotes.Margin = new Thickness(0, 0, 8, 0);

			var btnUpdateNow = MakeButton("Update Now", AccentBlurple, Colors.White, double.NaN, 34);
			btnUpdateNow.BorderThickness = new Thickness(0);

			btnLater.Click += (s, e) => dlg.Close();
			btnNotes.Click += (s, e) =>
			{
				try { Process.Start(new ProcessStartInfo { FileName = htmlUrl ?? GitHubReleasesPageUrl, UseShellExecute = true }); }
				catch { }
			};
			btnUpdateNow.Click += async (s, e) =>
			{
				btnUpdateNow.IsEnabled = false;
				btnLater.IsEnabled = false;
				btnNotes.IsEnabled = false;
				modalStatus.Visibility = Visibility.Visible;
				modalStatus.Foreground = new SolidColorBrush(AccentCyan);
				modalStatus.Text = "Downloading " + tag + "...";
				bool ok = await InstallUpdateAsync(msg =>
				{
					modalStatus.Visibility = Visibility.Visible;
					modalStatus.Text = msg;
				});
				if (!ok)
				{
					modalStatus.Foreground = new SolidColorBrush(AccentRed);
					btnUpdateNow.IsEnabled = true;
					btnLater.IsEnabled = true;
					btnNotes.IsEnabled = true;
				}
			};

			btnRow.Children.Add(btnLater);
			btnRow.Children.Add(btnNotes);
			btnRow.Children.Add(btnUpdateNow);
			root.Children.Add(btnRow);

			card.Child = root;
			dlg.Content = card;
			card.MouseLeftButtonDown += (s, e) => { try { dlg.DragMove(); } catch { } };

			try { dlg.Show(); }
			catch { _activeUpdateModal = null; }
		}

		private async Task<bool> InstallUpdateAsync(Action<string> progressCallback = null)
		{
			if (string.IsNullOrEmpty(_latestDownloadUrl)) return false;
			if (_btnInstallUpdate != null) _btnInstallUpdate.IsEnabled = false;
			if (_btnCheckUpdates != null) _btnCheckUpdates.IsEnabled = false;
			string dlMsg = "Downloading " + _latestReleaseTag + "...";
			_updateStatusText.Text = dlMsg;
			_updateStatusText.Foreground = new SolidColorBrush(AccentCyan);
			if (progressCallback != null) progressCallback(dlMsg);

			try
			{
				byte[] bytes = await UpdateHttp.GetByteArrayAsync(_latestDownloadUrl);
				if (bytes == null || bytes.Length < 50000 || bytes[0] != 0x4D || bytes[1] != 0x5A)
				{
					throw new Exception("Downloaded file is not a valid Windows executable.");
				}

				string currentExe = Process.GetCurrentProcess().MainModule.FileName;
				string currentDir = System.IO.Path.GetDirectoryName(currentExe);
				string stagedPath = System.IO.Path.Combine(currentDir, "DiscordQuestStudio.exe.new");
				bool canReplaceInPlace = true;
				try
				{
					File.WriteAllBytes(stagedPath, bytes);
				}
				catch
				{
					canReplaceInPlace = false;
				}

				if (canReplaceInPlace)
				{
					string applyMsg = "Applying update and restarting...";
					_updateStatusText.Text = applyMsg;
					if (progressCallback != null) progressCallback(applyMsg);
					try { if (_keepaliveCts != null) _keepaliveCts.Cancel(); } catch { }
					await StopQuestsAsync();
					_cdp.Dispose();

					string batPath = System.IO.Path.Combine(System.IO.Path.GetTempPath(), "qstudio_update_" + Guid.NewGuid().ToString("N") + ".cmd");
					string script = "@echo off\r\n"
						+ "for /L %%i in (1,1,12) do (\r\n"
						+ "  ping 127.0.0.1 -n 2 > nul\r\n"
						+ "  move /Y \"" + stagedPath + "\" \"" + currentExe + "\" > nul 2>&1 && goto launch\r\n"
						+ ")\r\n"
						+ ":launch\r\n"
						+ "start \"\" \"" + currentExe + "\"\r\n"
						+ "del \"%~f0\"\r\n";
					File.WriteAllText(batPath, script, Encoding.ASCII);

					Process.Start(new ProcessStartInfo
					{
						FileName = "cmd.exe",
						Arguments = "/c \"" + batPath + "\"",
						WindowStyle = ProcessWindowStyle.Hidden,
						CreateNoWindow = true,
						UseShellExecute = false
					});

					_isShuttingDown = true;
					if (_activeUpdateModal != null)
					{
						try { _activeUpdateModal.Close(); } catch { }
					}
					Application.Current.Shutdown();
					return true;
				}
				else
				{
					string downloadsDir = System.IO.Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), "Downloads");
					string dlOut = System.IO.Path.Combine(downloadsDir, "DiscordQuestStudio-" + (_latestReleaseTag ?? "latest") + ".exe");
					File.WriteAllBytes(dlOut, bytes);
					string savedMsg = "Saved update to: " + dlOut;
					_updateStatusText.Text = savedMsg;
					_updateStatusText.Foreground = new SolidColorBrush(AccentGreen);
					if (progressCallback != null) progressCallback(savedMsg);
					if (_btnInstallUpdate != null) _btnInstallUpdate.IsEnabled = true;
					if (_btnCheckUpdates != null) _btnCheckUpdates.IsEnabled = true;
					try { Process.Start("explorer.exe", "/select,\"" + dlOut + "\""); } catch { }
					return true;
				}
			}
			catch (Exception ex)
			{
				string errMsg = "Update download failed: " + ex.Message;
				_updateStatusText.Text = errMsg;
				_updateStatusText.Foreground = new SolidColorBrush(AccentRed);
				if (progressCallback != null) progressCallback(errMsg);
				if (_btnInstallUpdate != null) _btnInstallUpdate.IsEnabled = true;
				if (_btnCheckUpdates != null) _btnCheckUpdates.IsEnabled = true;
				return false;
			}
		}

		private async void OnWindowClosing(object sender, System.ComponentModel.CancelEventArgs e)
		{
			if (_isShuttingDown) return;
			_isShuttingDown = true;
			try { if (_keepaliveCts != null) _keepaliveCts.Cancel(); } catch { }
			if (_cdp.IsOpen)
			{
				e.Cancel = true;
				try
				{
					await StopQuestsAsync();
				}
				catch { }
				_cdp.Dispose();
				Application.Current.Shutdown();
			}
		}

		private static string FormatTaskLabel(string t)
		{
			switch (t)
			{
				case "WATCH_VIDEO": return "Video Watch";
				case "WATCH_VIDEO_ON_MOBILE": return "Mobile Video";
				case "PLAY_ON_DESKTOP": return "Play Game";
				case "STREAM_ON_DESKTOP": return "Stream in VC";
				case "PLAY_ACTIVITY": return "Play Activity";
				case "ACHIEVEMENT_IN_ACTIVITY": return "Launch Activity";
				case "ACHIEVEMENT_IN_GAME": return "Game Achievement";
				case "ACHIEVEMENT_IN_PLATFORM": return "Platform Quest";
				case "PLAY_ON_XBOX": return "Xbox Console";
				case "PLAY_ON_PLAYSTATION": return "PlayStation Console";
				default: return t ?? "Unknown";
			}
		}

		private static string FormatClock(int sec)
		{
			int s = Math.Max(0, sec);
			int m = s / 60;
			int r = s % 60;
			return m.ToString("00") + ":" + r.ToString("00");
		}

		private static string FormatHumanDuration(int sec)
		{
			int s = Math.Max(0, sec);
			int h = s / 3600;
			int m = (s % 3600) / 60;
			int r = s % 60;
			if (h > 0) return h + "h " + m + "m " + r + "s";
			if (m > 0) return m + "m " + r + "s";
			return r + "s";
		}

		private static QuestItem ParseQuest(Dictionary<string, object> d)
		{
			return new QuestItem
			{
				Id = GetStr(d, "id"),
				QuestName = GetStr(d, "questName") ?? "Unnamed Quest",
				ApplicationName = GetStr(d, "applicationName") ?? "",
				RewardName = GetStr(d, "rewardName") ?? "Quest Reward",
				ClaimPlatform = GetInt(d, "claimPlatform"),
				TaskName = GetStr(d, "taskName") ?? "UNKNOWN",
				TaskTitle = GetStr(d, "taskTitle") ?? "",
				TaskDescription = GetStr(d, "taskDescription") ?? "",
				Supported = GetBool(d, "supported"),
				Interactive = GetBool(d, "interactive"),
				IsStepTask = GetBool(d, "isStepTask"),
				SecondsNeeded = GetInt(d, "secondsNeeded"),
				SecondsDone = GetInt(d, "secondsDone"),
				EnrolledAt = GetStr(d, "enrolledAt"),
				CompletedAt = GetStr(d, "completedAt"),
				ClaimedAt = GetStr(d, "claimedAt"),
				ExpiresAt = GetStr(d, "expiresAt"),
				Expired = GetBool(d, "expired"),
				State = GetStr(d, "state") ?? "ready"
			};
		}

		private static string GetStr(Dictionary<string, object> d, string k)
		{
			object v;
			return d != null && d.TryGetValue(k, out v) && v != null ? v.ToString() : null;
		}
		private static int GetInt(Dictionary<string, object> d, string k)
		{
			object v;
			int n;
			return d != null && d.TryGetValue(k, out v) && v != null && int.TryParse(v.ToString(), out n) ? n : 0;
		}
		private static bool GetBool(Dictionary<string, object> d, string k)
		{
			object v;
			bool b;
			return d != null && d.TryGetValue(k, out v) && v != null && bool.TryParse(v.ToString(), out b) && b;
		}
		private static Dictionary<string, object> GetDict(Dictionary<string, object> d, string k)
		{
			object v;
			return d != null && d.TryGetValue(k, out v) ? v as Dictionary<string, object> : null;
		}
	}
}
