# Checks on a real Windows PC

To do once before a release, with the Dock on in rustyfiles. Write down the Windows version and what you saw: the pull request to the
add-on list asks for it.

1. **Numbers.** Run `rustymeter-cli week`, then compare as in [compare-with-ccusage.md](compare-with-ccusage.md).
2. **Start.** Open `rustymeter.exe`. Windows may warn that it does not know the publisher, because the program is not signed. The panel
   opens and the capsule stands beside the clock, at the clock's height.
3. **Dock.** Hide and show the Dock, open the tray, switch to a full-screen window and back. The capsule goes and comes with it.
4. **Panel.** Try each period and list, the wheel, the arrow keys, Esc and a click elsewhere.
5. **Live numbers.** Ask Claude Code something. The cost changes within 15 seconds.
6. **Look.** Change theme, accent, font and text size in rustyfiles. Capsule and panel follow without a restart. Try 125 % or 150 %
   display scaling too.
7. **Twice.** Open it again: one copy runs, and its panel opens.
8. **Start with Windows.** Turn it on, sign out and in again. The capsule comes without the panel.
9. **Update.** Start a copy from another folder while the first one runs. The first one ends.
10. **Leaks.** Open and close the panel 30 times, wait a minute and compare Memory, Handles, GDI objects and USER objects in Task
    Manager's Details tab. Repeat. They may rise at first and must then stay.
11. **Rest.** CPU stays at 0 % while nothing happens.
12. **Remove.** `rustymeter.exe --uninstall` while it runs. The program ends and *Start with Windows* is gone from Task Manager's Startup
    apps.
