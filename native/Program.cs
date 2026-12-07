using System;
using System.Linq;
using System.Threading;
using System.Windows;

namespace DiscordQuestStudio
{
	public static class Program
	{
		[STAThread]
		public static void Main(string[] args)
		{
			bool isSmokeTest = args != null && args.Any(a => string.Equals(a, "--ui-smoke-test", StringComparison.OrdinalIgnoreCase));
			bool createdNew;
			using (var mutex = new Mutex(true, @"Local\DiscordQuestStudioNativeV3", out createdNew))
			{
				if (!createdNew && !isSmokeTest)
				{
					MessageBox.Show("Discord Quest Studio is already running.", "Discord Quest Studio", MessageBoxButton.OK, MessageBoxImage.Information);
					return;
				}
				var app = new Application();
				app.Run(new StudioWindow(isSmokeTest));
			}
		}
	}
}
