# Checks on a real Windows PC

To do once before a release, with the Dock on in rustyfiles. Write down the Windows version and what you saw: the pull request to the
add-on list asks for it.

1. **Numbers.** Run `rustymeter-cli week`, then compare as in [compare-with-ccusage.md](compare-with-ccusage.md).
2. **Start.** Open `rustymeter.exe`. Windows may warn that it does not know the publisher, because the program is not signed. The panel
   opens on the accounts, and the capsule stands in the Dock, at the clock's height.
3. **Dock.** Hide and show the Dock, open the tray, switch to a full-screen window and back. The capsule goes and comes with it.
4. **Little room.** Open more and more apps. The capsule gets smaller, then moves beside Start, then waits in the tray, and never lies over
   the Dock or a window. Let the icons grow under the pointer: they pass over the capsule. Close the apps again: it comes back.
5. **Accounts.** Without Codex on the PC: *Install and sign in* opens a window with winget, then one with the sign-in, then the browser, and the
   page shows the account. Close the first window early: the page says that it was not installed. Then turn on the limits and compare them with `/usage` in Claude Code and with
   ChatGPT's usage page.
6. **Quick access.** Add a file, a folder and a copied link, drop one on the capsule, open each, remove one. Open a recent project's folder
   and its tool.
7. **Settings.** Try each. Ctrl+Alt+U opens and closes the panel from another program. Look at Hindi: its letters come from another font.
8. **Panel.** Try each page, period and list, the wheel, Tab and Enter, Esc and a click elsewhere.
9. **Live numbers.** Ask Claude Code something. The cost changes within 15 seconds. Use another tool too and look under *Tools*.
10. **Look.** Change theme, accent, font and text size in rustyfiles. Capsule and panel follow without a restart. Try 125 % or 150 %
   display scaling too.
11. **Twice.** Open it again: one copy runs, and its panel opens.
12. **Start with Windows.** Turn it on, sign out and in again. The capsule comes without the panel.
13. **Update.** Start a copy from another folder while the first one runs. The first one ends.
14. **Leaks.** Open and close the panel 30 times, wait a minute and compare Memory, Handles, GDI objects and USER objects in Task
    Manager's Details tab. Repeat. They may rise at first and must then stay.
15. **Rest.** CPU stays at 0 % while nothing happens.
16. **Remove.** `rustymeter.exe --uninstall` while it runs. The program ends and *Start with Windows* is gone from Task Manager's Startup
    apps.
