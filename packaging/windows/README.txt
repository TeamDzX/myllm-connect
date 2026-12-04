MyLLM Connect for Windows - version 0.2.0
==========================================

Run a private AI on this PC and use it from the MyLLM app on your iPhone,
at home or out and about. Your prompts go straight from your phone to your
own computer. Nothing passes through our servers.

This zip contains:
  MyLLM Connect_0.2.0_x64-setup.exe   the installer
  README.txt                          this file


BEFORE YOU START
----------------
You need:
  1. Windows 10 or 11 (64-bit).
  2. Ollama, with at least one model downloaded.
       Get it from https://ollama.com, then for example run:  ollama pull llama3.2
  3. Tailscale, installed and signed in (a free account is enough).
       Get it from https://tailscale.com/download
       Tailscale gives your PC a secure web address your iPhone trusts.
       Install it on your iPhone too and sign in with the same account.
  4. The MyLLM app on your iPhone:
       https://apps.apple.com/gb/app/myllm-local-ai-agent/id6760704297

MyLLM Connect checks the first three for you and tells you what to do if
something is missing.


INSTALL
-------
1. Double-click "MyLLM Connect_0.2.0_x64-setup.exe".
2. Windows may show "Windows protected your PC". The installer is not
   code-signed yet. Click "More info", then "Run anyway".
3. No administrator rights are needed: it installs for your account only.

To update later, run the new installer. Your phone stays paired and your
settings are kept.


PAIR YOUR IPHONE
----------------
1. Open MyLLM Connect from the Start menu.
2. Click "Get started". It checks your model, then the secure link.
3. Click "Share with my phone". A QR code appears.
4. On your iPhone open MyLLM, go to Settings > Pair a Backend, and scan
   the code.

That's it. Your phone now chats with the AI on this PC.

MyLLM Connect lives in the system tray (bottom-right of the taskbar; you
may need the ^ arrow to see it). Closing the window keeps it running.
Use the tray menu to open it again, stop sharing, or quit.


SETTINGS
--------
Open at login
    Starts MyLLM Connect quietly in the tray when you sign in to Windows,
    and resumes sharing if it was on.

Keep computer awake while sharing
    Stops the PC going to sleep on its own while your phone may need it.
    A laptop still sleeps when you close the lid.

Stop sharing
    Your phone can no longer reach this PC until you share again.

Rotate access key
    Makes a new key and a new QR code. Phones paired with the old key stop
    working, so use this if a phone is lost. Re-scan the new code on the
    phones you keep.

Quitting MyLLM Connect also closes the secure link. It reopens next time
you start the app.


TROUBLESHOOTING
---------------
"Almost there - open Tailscale and sign in"
    Open Tailscale from the tray, sign in, then click "Try again".

"Tailscale is switched off"
    Open Tailscale from the tray and click Connect, then "Try again".

"One more step: allow secure connections for your account"
    New Tailscale accounts need this switched on once. Click "Open
    settings", turn it on in the Tailscale page that opens, then "Try again".

"Ollama is installed but not open"
    Start the Ollama app, then click "Check again".

"Ollama is running, but there's no model yet"
    Open Command Prompt or PowerShell, run one of the commands shown (for
    example  ollama pull llama3.2 ), wait for it to finish, then "Check again".

"MyLLM Connect couldn't start its local service"
    Another program is using all of its ports (11435-11444). Quit any other
    copy of MyLLM Connect, or the program using those ports, and reopen it.

The phone can't connect
    Make sure Tailscale is on and signed in on both the PC and the iPhone,
    with the same account, and that the PC is awake.


UNINSTALL
---------
Settings > Apps > Installed apps > MyLLM Connect > Uninstall.

This removes everything MyLLM Connect added: the program, its shortcut,
"Open at login", the secure link in Tailscale, your access key and its
settings. Phones paired with this PC will stop working; pair again after
reinstalling.

Uninstalling does NOT remove Ollama, your models or Tailscale. Remove those
separately if you no longer want them.


PRIVACY AND SECURITY
--------------------
- Only devices signed in to your own Tailscale account can reach this PC,
  and only with the access key from your QR code. Treat that code like a
  password: don't share a screenshot of it.
- Your conversations are never sent to Opticell.


MORE HELP
---------
Download page: https://www.opticell-limited.com/myllm
Source code and issues: https://github.com/TeamDzX/myllm-connect
License: Apache-2.0 (free and open source).

(c) Opticell Limited
