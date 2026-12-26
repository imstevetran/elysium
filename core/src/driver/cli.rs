use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "elysium", version, about = "Elysium 2.0 compiler")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Build an Elysium source file
    Build {
        /// Path to the .ely or .elyx source file
        file: PathBuf,
        /// Output file path (default: a.out)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Target environment for stub resolution (default: local)
        #[arg(long, default_value = "local")]
        env: String,
        /// What to build for: native (default), web, js, dart, flutter, ios, android, xcode, compose, wasm32 (`elysium targets` lists them)
        #[arg(long, default_value = "native")]
        target: String,
        /// A build to ship: optimized, without symbols or debug info, obfuscated where the target can be
        #[arg(long)]
        release: bool,
        /// Put a web page's source maps, with your source, next to the page (to show the source on purpose)
        #[arg(long)]
        source_maps: bool,
        /// --target arduino: the board, as arduino-cli names it (default esp32:esp32:esp32; `arduino-cli board listall` lists them)
        #[arg(long)]
        board: Option<String>,
        /// --target web: screens at real paths (example.com/house/3), whatever elysium.json says
        #[arg(long, conflicts_with = "hash")]
        paths: bool,
        /// --target web: screens in the address's hash (example.com/#/house/3), whatever elysium.json says
        #[arg(long)]
        hash: bool,
        /// --target web: the folder the site is served from, such as /docs/ (with --paths; elysium.json's ui.browser.base)
        #[arg(long)]
        base: Option<String>,
    },
    /// Run an Elysium source file (compile and execute)
    Run {
        /// Path to the .ely or .elyx source file
        file: PathBuf,
        /// Target environment for stub resolution (default: local)
        #[arg(long, default_value = "local")]
        env: String,
        /// What to run on: native (default), js (Node), dart, flutter, ios, android
        #[arg(long, default_value = "native")]
        target: String,
        /// Save every state change of a Flutter app to this file, for a test
        /// to replay with `elysiumReplay(...)`
        #[arg(long, value_name = "FILE")]
        record: Option<PathBuf>,
        /// --target arduino: the board, as arduino-cli names it (esp32:esp32:esp32), or `host` to run the sketch on this computer with simulated pins
        #[arg(long)]
        board: Option<String>,
        /// --target arduino: the port the board is plugged into (`arduino-cli board list` shows it)
        #[arg(long)]
        port: Option<String>,
        /// Arguments for the program, after `--` (`elysium run app.ely -- notes.txt -v`); it reads them with `env.args()`
        #[arg(last = true)]
        args: Vec<String>,
    },
    /// Get a library into the project, now: from the Elysium registry, or by porting the npm package of that name when its license allows (then shared for review unless --private)
    Add {
        /// The package: `name` or `name@version` (an npm name works), `pypi:name` for a Python package, or a package folder
        package: String,
        /// Keep the port in this project: don't share it for review
        #[arg(long)]
        private: bool,
        /// Port it again even if it's there
        #[arg(long)]
        force: bool,
    },
    /// Send a package that `elysium add` ported to the Elysium registry for review (a pull request with only that package)
    Share {
        /// The package's name in elysium_modules/
        name: String,
    },
    /// Start a project: app, web, game, cli, server or service (`elysium new game my-game`), or one from the template gallery (`elysium new games platformer my-game`; `elysium new --list` shows them)
    New {
        /// What to make: app (iOS, Android, desktop, web), web, game, cli, server or service; or a category of templates (games)
        kind: Option<String>,
        /// The project's name, which is also its folder (or, after a category, the template)
        name: Option<String>,
        /// After a category and a template: the project's name
        project: Option<String>,
        /// Show the template gallery (all of it, or a category's)
        #[arg(long)]
        list: bool,
        /// Make it in this folder instead
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// Tell AI coding agents to write Elysium here: AGENTS.md (the guide), an Elysium skill (Cursor, Claude Code, Codex), and each agent's own file (Claude Code, Gemini, Copilot, Cursor, Windsurf, Cline, Kiro, Amazon Q, Continue, Junie, Aider), keeping what's already in them
    Agents {
        /// The project folder (default: here)
        dir: Option<PathBuf>,
    },
    /// Empty Elysium's build cache, to free disk space (the next build of each program takes longer, as the cache fills again)
    Clean,
    /// Build, serve and rebuild on every save; the page reloads itself
    Dev {
        /// Path to the .ely or .elyx source file
        file: PathBuf,
        /// Target environment for stub resolution (default: local)
        #[arg(long, default_value = "local")]
        env: String,
        /// What to run on: web (default)
        #[arg(long, default_value = "web")]
        target: String,
    },
    /// Draw a picture of the program, as Mermaid (GitHub, VS Code and most
    /// docs tools draw it): `flow` (a function's flow chart), `calls` (which
    /// function calls which), `modules` (which file imports which), `data`
    /// (a UML class diagram) or `infra` (servers, jobs, hosts, files and
    /// devices it uses). `-o chart.html` writes a page that shows it,
    /// `-o chart.md` a Markdown block
    Diagram {
        /// flow, calls, modules, data or infra
        kind: String,
        /// The program's entry file (.ely or .elyx)
        file: PathBuf,
        /// For `flow`: the function (`grade`, or `Room.area` for a method); main by default
        #[arg(long)]
        func: Option<String>,
        /// Write it to this file (.mmd, .md or .html) instead of printing it
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// What a device has: `elysium hardware Esp32S3` prints its profile
    /// (what it inherits included, and where each figure comes from).
    /// With no name, the profiles and the hardware kinds there are. Give the
    /// program's file to include the profiles and kinds it declares or imports
    Hardware {
        /// A profile (`Esp32S3`, `RaspberryPi5`, or one the program declares)
        name: Option<String>,
        /// The program's entry file, for its own profiles and kinds
        #[arg(long)]
        file: Option<PathBuf>,
    },
    /// Where things run: with no file, each standard module on each
    /// platform; with a program's file or a package's folder, the platforms
    /// it runs on and the calls that stop it on the others
    Compat {
        /// A program's entry file, or a package's folder
        path: Option<PathBuf>,
        /// Print the table as docs/COMPAT.md has it
        #[arg(long)]
        markdown: bool,
    },
    /// Serve the Language Server Protocol on stdin and stdout, so an
    /// editor marks Elysium's problems as you type
    Lsp,
    /// Serve the Model Context Protocol on stdin and stdout, so a coding
    /// agent can check, run, test and build Elysium, add packages and look
    /// things up (`claude mcp add elysium -- elysium mcp`)
    Mcp {
        /// The project folder (default: the current folder)
        #[arg(long)]
        root: Option<PathBuf>,
    },
    /// Type-check an Elysium source file without compiling
    Check {
        /// Path to the .ely or .elyx source file
        file: PathBuf,
        /// Target environment for stub resolution (default: local)
        #[arg(long, default_value = "local")]
        env: String,
    },
    /// Lay out Elysium files the one way (indentation and blank lines;
    /// only whitespace changes). Files or folders; the current folder by default
    Fmt {
        paths: Vec<PathBuf>,
        /// Change nothing: list the files that aren't formatted, and fail if any
        #[arg(long)]
        check: bool,
    },
    /// Highlight an Elysium source file with syntax coloring
    Highlight {
        /// Path to the .ely or .elyx source file
        file: PathBuf,
        /// Output format (ansi, html)
        #[arg(long, default_value = "ansi")]
        format: String,
        /// Output file (default: stdout for ansi, file for html)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Lint an Elysium source file
    Lint {
        /// Path to the .ely or .elyx source file
        file: PathBuf,
        /// Output format (text, json)
        #[arg(long, default_value = "text")]
        format: String,
    },
    /// Generate HTML CSS for syntax highlighting
    HighlightCss,
    /// List the targets `build --target` and `run --target` take
    Targets,
    /// Launch the interactive REPL (Read-Eval-Print Loop)
    Repl,
    /// Generate Markdown documentation from a source file
    Doc {
        /// Path to the .ely source file
        file: PathBuf,
        /// Output file (default: stdout)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Generate a dependency graph (DOT or JSON) from a source file
    DepGraph {
        /// Path to the .ely source file
        file: PathBuf,
        /// Output format (dot, json)
        #[arg(long, default_value = "dot")]
        format: String,
        /// Output file (default: stdout)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Generate test stubs from a source file
    GenTest {
        /// Path to the .ely source file
        file: PathBuf,
        /// Output file (default: stdout)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Run spec-driven tests (transform spec/feat/expect into runtime assertions)
    Test {
        /// A .ely or .elyx file, or a folder of them (default: the folder of the project's entry, or src/)
        path: Option<PathBuf>,
        /// Run tests without executing (just type-check and show spec structure)
        #[arg(long)]
        dry_run: bool,
        /// Target environment for stub resolution (default: test)
        #[arg(long, default_value = "test")]
        env: String,
        /// What to run the tests on: js (default, Node), dart, or native (compiled through Rust)
        #[arg(long, default_value = "js")]
        target: String,
    },
    /// Update package dependencies to latest compatible versions
    Update {
        /// Target package (omit to check all dependencies)
        package: Option<String>,
        /// Apply updates to elysium.json (default: dry-run / list only)
        #[arg(short, long)]
        apply: bool,
        /// Update to latest version (ignores constraint range)
        #[arg(long)]
        latest: bool,
        /// Force downgrade if latest is lower than current
        #[arg(long)]
        force: bool,
    },
    /// Migrate Elysium source files — automatically update syntax to the latest dialect
    Migrate {
        /// Path to a .ely source file or directory (default: recursive scan)
        file: Option<PathBuf>,
        /// Skip files that are already up-to-date
        #[arg(long)]
        check: bool,
        /// Only show what would change, don't write anything
        #[arg(long)]
        dry_run: bool,
        /// Force migration even for patterns marked as "requires manual review"
        #[arg(long)]
        force: bool,
    },
    /// Port a JavaScript package (a folder with package.json) or a Python
    /// package (pyproject.toml, setup.py or setup.cfg) to Elysium exactly,
    /// with its tests: the result runs with no edits by hand.
    Port {
        /// The package's folder
        dir: PathBuf,
        /// Where to write the port (default: `<name>_ely` beside the package)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Port a TypeScript or JavaScript file to Elysium (.ely).
    /// .jsx / .tsx files are automatically written as .elyx.
    PortJs {
        /// Path to the .ts or .js source file
        file: PathBuf,
        /// Output file (default: stdout)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Language override (typescript, javascript) — auto-detected from extension by default
        #[arg(long)]
        lang: Option<String>,
    },
    /// Port a Python file to Elysium (.ely). A `test_*.py` file's tests
    /// (pytest) become `spec` blocks.
    PortPy {
        /// Path to the .py source file
        file: PathBuf,
        /// Output file (default: stdout)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Scaffold a new package directory in packages/
    Init {
        /// Package name (e.g. "my-pkg")
        name: String,
        /// Package description
        #[arg(long)]
        description: Option<String>,
        /// Package version (default: 0.1.0)
        #[arg(long, default_value = "0.1.0")]
        version: String,
        /// Package author
        #[arg(long)]
        author: Option<String>,
        /// Package repository URL
        #[arg(long)]
        repository: Option<String>,
    },
    /// Install package dependencies from the EPM registry
    Install {
        /// Package name to install (omit to install all dependencies from elysium.json)
        package: Option<String>,
    },
    /// Publish a package to the EPM registry
    Publish {
        /// Path to the package directory (default: current directory)
        path: Option<PathBuf>,
    },
    /// The registry's own tools: its automated reviewer and its merge driver
    #[command(subcommand)]
    Registry(RegistryCommand),
}

#[derive(Subcommand)]
pub enum RegistryCommand {
    /// Review a pull request to the registry (checked out at its head): merge, a person, or change
    Review {
        /// The registry checkout
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// The branch it goes into
        #[arg(long, default_value = "origin/main")]
        base: String,
        /// Who opened the pull request (their GitHub login)
        #[arg(long)]
        author: String,
        /// Also run the package's own tests (only where nothing can be written)
        #[arg(long)]
        run_tests: bool,
        /// Write the review as JSON here
        #[arg(long)]
        json: Option<PathBuf>,
        /// Write the review as a pull request comment here
        #[arg(long)]
        markdown: Option<PathBuf>,
    },
    /// git's merge driver for registry.json (`%O %A %B`): both sides' additions go in
    MergeIndex { base: PathBuf, ours: PathBuf, theirs: PathBuf },
}
