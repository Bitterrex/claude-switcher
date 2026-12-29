CLAUDE SWITCHER - WINDOWS BUILD PACKAGE
=======================================

This ZIP contains the Rust project and an automatic Windows build workflow.
It does NOT contain a compiled EXE yet. I cannot compile Windows executables
in this environment.

HOW TO GET THE EXE WITHOUT INSTALLING RUST
------------------------------------------

1. Open https://github.com/new and create a new empty repository.
2. Extract this ZIP.
3. Upload all extracted files and folders to that repository.
   Make sure the .github/workflows/build-windows.yml file is included.
4. In the repository, open the Actions tab.
5. Select "Build Claude Switcher for Windows".
6. Click "Run workflow".
7. When it finishes, open the completed run and download the
   "ClaudeSwitcher-Windows-x64" artifact.
8. Extract that artifact ZIP and double-click claude-switcher.exe.

You do NOT need Rust or Cargo installed on your PC. GitHub's Windows
build machine installs Rust temporarily and compiles the app for you.

REQUIREMENT
-----------
Microsoft Edge WebView2 Runtime. It is usually already installed on
Windows 11. If not, install the Evergreen Runtime from:
https://developer.microsoft.com/microsoft-edge/webview2/

IMPORTANT
---------
This is a wrapper around claude.ai, not the official Claude Desktop app.
Each account has a separate persistent web profile. Sign in to each account
inside the app. The app does not ask for or store your passwords separately.

The first build may fail if upstream Rust crate APIs have changed. If it does,
share the GitHub Actions error log and I can help fix the build.
