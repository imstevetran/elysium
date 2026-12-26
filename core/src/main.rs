use clap::Parser;
use std::path::PathBuf;

use elysium::driver;
use elysium::driver::cli;
use elysium::epm::{init, install, migrate, publish, update};

fn main() {
    let cli = cli::Cli::parse();

    let result = match &cli.command {
        cli::Commands::Build { file, output, env, target, release, source_maps, board, paths, hash, base } => {
            let paths = if *paths { Some(true) } else if *hash { Some(false) } else { None };
            driver::options::set(driver::options::BuildOptions { release: *release, source_maps: *source_maps, board: board.clone(), port: None, paths, base: base.clone() });
            let env = driver::resolve_env_alias(file, env);
            match driver::build_for(target, file, output.clone(), &env) {
                Ok(true) => Ok(()),
                Err(e) => Err(e),
                Ok(false) => unreachable!("every target is built by build_for"),
            }
        }
        cli::Commands::Run { file, env, target, record, args, board, port } => {
            driver::options::set(driver::options::BuildOptions { board: board.clone(), port: port.clone(), ..Default::default() });
            let env = driver::resolve_env_alias(file, env);
            // The program reads them with `env.args()`, on every target.
            if !args.is_empty() {
                let list = serde_json::to_string(args).unwrap_or_else(|_| "[]".into());
                // SAFETY: set before any thread is started.
                unsafe { std::env::set_var("ELYSIUM_ARGS", list) };
            }
            match driver::run_for(target, file, &env, record.as_ref()) {
                Ok(true) => Ok(()),
                Err(e) => Err(e),
                Ok(false) => unreachable!("every target is run by run_for"),
            }
        }
        cli::Commands::Dev { file, env, target } => {
            let env = driver::resolve_env_alias(file, env);
            driver::dev(file, &env, target)
        }
        cli::Commands::Diagram { kind, file, func, out } => driver::diagram(kind, file, func.as_deref(), out.as_deref()),
        cli::Commands::Hardware { name, file } => driver::hardware(name.as_deref(), file.as_deref()),
        cli::Commands::Compat { path, markdown } => driver::compat::command(path.as_deref(), *markdown),
        cli::Commands::Lsp => driver::serve_lsp(),
        cli::Commands::Mcp { root } => driver::serve_mcp(root.clone()),
        cli::Commands::Fmt { paths, check } => driver::format_paths(paths, *check),
        cli::Commands::Check { file, env } => {
            let env = driver::resolve_env_alias(file, env);
            driver::check_file(file, &env)
        }
        cli::Commands::Highlight { file, format, output } => {
            driver::highlight_file(file, format, output)
        }
        cli::Commands::Lint { file, format } => driver::lint_file(file, format),
        cli::Commands::Targets => {
            for (t, what) in driver::TARGETS {
                println!("  {:<14} {}", t, what);
            }
            Ok(())
        }
        cli::Commands::HighlightCss => {
            println!("{}", elysium::highlighter::css());
            Ok(())
        }
        cli::Commands::Repl => {
            let mut repl = elysium::debug::Repl::new();
            repl.run()
        }
        cli::Commands::Doc { file, output } => driver::doc_file(file, output),
        cli::Commands::DepGraph { file, format, output } => {
            driver::dep_graph_file(file, format, output)
        }
        cli::Commands::Test { path, dry_run, env, target } => driver::cmd_test(
            path,
            *dry_run,
            &driver::resolve_env_alias(
                &path
                    .as_ref()
                    .cloned()
                    .unwrap_or_else(driver::default_test_dir),
                env,
            ),
            target,
        ),
        cli::Commands::Update { package, apply, latest, force } => {
            update::cmd_update(package.as_deref(), *apply, *latest, *force)
        }
        cli::Commands::Migrate { file, check, dry_run, force } => {
            migrate::cmd_migrate(file.as_ref(), *check, *dry_run, *force)
        }
        cli::Commands::GenTest { file, output } => driver::gen_test_file(file, output),
        cli::Commands::Init { name, description, version, author, repository } => init::cmd_init(
            name,
            description.as_deref(),
            version,
            author.as_deref(),
            repository.as_deref(),
        ),
        cli::Commands::Add { package, private, force } => {
            let here = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            elysium::epm::add::add(package, &here, &elysium::epm::add::AddOptions { private: *private, force: *force })
        }
        cli::Commands::Share { name } => {
            let here = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            let root = elysium::epm::manifest::find_project_root(&here).unwrap_or(here);
            elysium::epm::share::share(&root.join("elysium_modules").join(name))
                .map(|link| println!("Shared for review: {}", link))
                .map_err(|why| elysium::error::CompileError::new(format!("couldn't share `{}`: {}", name, why)))
        }
        cli::Commands::New { kind, name, project, list, dir } => {
            use elysium::driver::{new_project, templates};
            let category = kind.as_deref().and_then(templates::category);
            match (kind.as_deref(), name.as_deref(), project.as_deref()) {
                // `elysium new --list`, `elysium new games --list`, or a category alone.
                (k, None, None) if *list || category.is_some() || k.is_none() => {
                    if k.is_some() && category.is_none() {
                        Err(elysium::error::CompileError::new(format!("there's no category of templates `{}`.\n{}", k.unwrap_or(""), templates::listing(None))))
                    } else {
                        print!("{}", templates::listing(category));
                        Ok(())
                    }
                }
                (Some(c), Some(t), Some(n)) => new_project::new_from_template(c, t, n, dir.as_deref()).map(|d| {
                    println!("Made {} (from the {}/{} template). Next:\n  cd {}\n  cat README.md", d.display(), category.unwrap_or(c), t, d.display());
                }),
                (Some(k), Some(t), None) if category.is_some_and(|c| templates::find(c, t).is_some()) => Err(elysium::error::CompileError::new(format!(
                    "the project needs a name too: `elysium new {} {} my-{}`",
                    k, t, t
                ))),
                (Some(k), Some(n), None) => new_project::new_project(k, n, dir.as_deref()).map(|d| {
                    println!("Made {} ({}). Next:\n  cd {}\n  cat README.md", d.display(), k, d.display());
                }),
                _ => Err(elysium::error::CompileError::new("write `elysium new <kind> <name>` (app, web, game, cli, server or service), or `elysium new <category> <template> <name>` (`elysium new --list` shows the templates)".to_string())),
            }
        }
        cli::Commands::Agents { dir } => {
            let dir = dir.clone().unwrap_or_else(|| PathBuf::from("."));
            let project = elysium::driver::new_project::project_of(&dir);
            elysium::driver::new_project::write_agent_files(&dir, project.as_ref().map(|(k, e)| (k.as_str(), e.as_str()))).map(|files| {
                if files.is_empty() {
                    println!("The agent files are up to date.");
                }
                for f in files {
                    println!("Wrote {}", f.display());
                }
            })
        }
        cli::Commands::Clean => elysium::driver::clean_cache().map(|(dir, bytes)| {
            println!("Emptied {}: {:.1} MB freed. The next build of each program takes longer while it fills again.", dir.display(), bytes as f64 / 1_000_000.0);
        }),
        cli::Commands::Install { package } => install::cmd_install(package.as_deref()),
        cli::Commands::Publish { path } => publish::cmd_publish(path.as_deref()),
        cli::Commands::Registry(cli::RegistryCommand::Review { dir, base, author, run_tests, json, markdown }) => {
            let review = elysium::epm::review::review(&elysium::epm::review::ReviewOptions { registry: dir, base, author, run_tests: *run_tests, ask_npm: true });
            let md = review.markdown();
            print!("{}", md);
            let written = json
                .as_ref()
                .map(|p| std::fs::write(p, serde_json::to_string_pretty(&review.to_json()).unwrap()))
                .unwrap_or(Ok(()))
                .and(markdown.as_ref().map(|p| std::fs::write(p, &md)).unwrap_or(Ok(())));
            match (written, review.verdict()) {
                (Err(e), _) => Err(elysium::error::CompileError::new(format!("couldn't write the review: {}", e))),
                (_, "change") => Err(elysium::error::CompileError::new("the pull request can't be merged as it is")),
                _ => Ok(()),
            }
        }
        cli::Commands::Registry(cli::RegistryCommand::MergeIndex { base, ours, theirs }) => {
            elysium::epm::review::merge_index(base, ours, theirs).map_err(elysium::error::CompileError::new)
        }
        cli::Commands::PortJs { file, output, lang } => driver::port_js_file(file, output, lang),
        cli::Commands::PortPy { file, output } => elysium::epm::port_py::port_py_file(file, output.as_deref()),
        cli::Commands::Port { dir, output } => {
            let out = output.clone().unwrap_or_else(|| {
                let name = dir.canonicalize().ok().and_then(|d| d.file_name().map(|n| n.to_string_lossy().to_string())).unwrap_or_else(|| "lib".into());
                dir.with_file_name(format!("{}_ely", name))
            });
            let python = !dir.join("package.json").is_file() && ["pyproject.toml", "setup.py", "setup.cfg"].iter().any(|f| dir.join(f).is_file());
            let ported = if python { elysium::epm::port_py::port_package(dir, &out) } else { elysium::epm::port_exact::port_package(dir, &out) };
            ported.map(|files| {
                for f in files {
                    println!("Wrote {}", f.display());
                }
            })
        }
    };

    if let Err(e) = result {
        eprintln!("Error: {}", e.message);
        eprint!("{}", e.place());
        std::process::exit(1);
    }
}

#[cfg(test)]
mod integration_tests {
    use std::path::PathBuf;
    use std::process::Command;

    /// Returns the project root directory (where the workspace Cargo.toml lives).
    fn project_root() -> PathBuf {
        // The test binary runs from the package directory, which is core/ for -p elysium.
        // Walk up to find the workspace Cargo.toml with [workspace] header.
        let mut dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        loop {
            let cargo_toml = dir.join("Cargo.toml");
            if cargo_toml.exists() {
                if let Ok(content) = std::fs::read_to_string(&cargo_toml) {
                    if content.contains("[workspace]") {
                        return dir;
                    }
                }
            }
            if !dir.pop() {
                break;
            }
        }
        // Fallback: assume we're in core/ and project root is parent
        let mut dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        if dir.ends_with("core") {
            dir.pop();
        }
        dir
    }

    fn abs_path(relative_path: &str) -> PathBuf {
        project_root().join(relative_path)
    }

    fn assert_check_ok(relative_path: &str) {
        let path = abs_path(relative_path);
        let output = Command::new("cargo")
            .args(["run", "--", "check"])
            .arg(&path)
            .output()
            .expect("failed to run cargo check");
        assert!(
            output.status.success(),
            "check failed:\nstderr: {}",
            String::from_utf8_lossy(&output.stderr),
        );
    }

    fn assert_highlight_ok(relative_path: &str, format: &str) {
        let path = abs_path(relative_path);
        let output = Command::new("cargo")
            .args(["run", "--", "highlight"])
            .arg(&path)
            .args(["--format", format])
            .output()
            .expect("failed to run cargo highlight");
        assert!(
            output.status.success(),
            "highlight {} failed:\nstderr: {}",
            format,
            String::from_utf8_lossy(&output.stderr),
        );
    }

    fn assert_lint_ok(relative_path: &str) {
        let path = abs_path(relative_path);
        let output = Command::new("cargo")
            .args(["run", "--", "lint"])
            .arg(&path)
            .args(["--format", "text"])
            .output()
            .expect("failed to run cargo lint");
        assert!(
            output.status.success(),
            "lint failed:\nstderr: {}",
            String::from_utf8_lossy(&output.stderr),
        );
    }

    fn assert_doc_ok(relative_path: &str) {
        let path = abs_path(relative_path);
        let output = Command::new("cargo")
            .args(["run", "--", "doc"])
            .arg(&path)
            .output()
            .expect("failed to run cargo doc");
        assert!(
            output.status.success(),
            "doc failed:\nstderr: {}",
            String::from_utf8_lossy(&output.stderr),
        );
    }

    fn assert_dep_graph_ok(relative_path: &str) {
        let path = abs_path(relative_path);
        let output = Command::new("cargo")
            .args(["run", "--", "dep-graph"])
            .arg(&path)
            .args(["--format", "dot"])
            .output()
            .expect("failed to run cargo dep-graph");
        assert!(
            output.status.success(),
            "dep-graph failed:\nstderr: {}",
            String::from_utf8_lossy(&output.stderr),
        );
    }

    fn assert_gen_test_ok(relative_path: &str) {
        let path = abs_path(relative_path);
        let output = Command::new("cargo")
            .args(["run", "--", "gen-test"])
            .arg(&path)
            .output()
            .expect("failed to run cargo gen-test");
        assert!(
            output.status.success(),
            "gen-test failed:\nstderr: {}",
            String::from_utf8_lossy(&output.stderr),
        );
    }

    #[test]
    fn test_integration_hello_check() {
        assert_check_ok("core/examples/hello.ely");
    }

    #[test]
    fn test_integration_counter_check() {
        assert_check_ok("core/examples/counter.ely");
    }

    #[test]
    fn test_integration_discount_check() {
        assert_check_ok("core/examples/discount.ely");
    }

    #[test]
    fn test_integration_todo_question_check() {
        assert_check_ok("core/examples/todo_question.ely");
    }

    #[test]
    fn test_integration_bench_check() {
        assert_check_ok("core/examples/bench.ely");
    }

    #[test]
    fn test_integration_use_math_alias_check() {
        assert_check_ok("core/examples/use_math_alias.ely");
    }

    #[test]
    fn test_integration_counter_elyx_check() {
        assert_check_ok("core/examples/counter.elyx");
    }

    #[test]
    fn test_integration_async_parallel_check() {
        assert_check_ok("core/examples/async_parallel.ely");
    }

    #[test]
    fn test_integration_highlight_ansi() {
        assert_highlight_ok("core/examples/hello.ely", "ansi");
    }

    #[test]
    fn test_integration_highlight_html() {
        assert_highlight_ok("core/examples/hello.ely", "html");
    }

    #[test]
    fn test_integration_highlight_todo_question() {
        assert_highlight_ok("core/examples/todo_question.ely", "ansi");
    }

    #[test]
    fn test_integration_highlight_bench() {
        assert_highlight_ok("core/examples/bench.ely", "ansi");
    }

    #[test]
    fn test_integration_lint_hello() {
        assert_lint_ok("core/examples/hello.ely");
    }

    #[test]
    fn test_integration_lint_todo_question() {
        assert_lint_ok("core/examples/todo_question.ely");
    }

    #[test]
    fn test_integration_lint_bench() {
        assert_lint_ok("core/examples/bench.ely");
    }

    #[test]
    fn test_integration_doc_hello() {
        assert_doc_ok("core/examples/hello.ely");
    }

    #[test]
    fn test_integration_doc_discount() {
        assert_doc_ok("core/examples/discount.ely");
    }

    #[test]
    fn test_integration_doc_todo_question() {
        assert_doc_ok("core/examples/todo_question.ely");
    }

    #[test]
    fn test_integration_doc_bench() {
        assert_doc_ok("core/examples/bench.ely");
    }

    #[test]
    fn test_integration_dep_graph_hello() {
        assert_dep_graph_ok("core/examples/hello.ely");
    }

    #[test]
    fn test_integration_dep_graph_discount() {
        assert_dep_graph_ok("core/examples/discount.ely");
    }

    #[test]
    fn test_integration_dep_graph_bench() {
        assert_dep_graph_ok("core/examples/bench.ely");
    }

    #[test]
    fn test_integration_gen_test_hello() {
        assert_gen_test_ok("core/examples/hello.ely");
    }

    #[test]
    fn test_integration_gen_test_discount() {
        assert_gen_test_ok("core/examples/discount.ely");
    }

    #[test]
    fn test_integration_gen_test_counter() {
        assert_gen_test_ok("core/examples/counter.ely");
    }

    #[test]
    fn test_integration_spec_keywords_check() {
        assert_check_ok("core/examples/spec_keywords.ely");
    }

    #[test]
    fn test_integration_import_alias_check() {
        assert_check_ok("core/examples/use_math_alias.ely");
    }
}
