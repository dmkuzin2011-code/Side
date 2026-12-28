use super::super::etc::split_args;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_args_handles_quotes_and_spaces() {
        assert_eq!(
            split_args(r#"echo "Hello, World!" 'a b'"#).unwrap(),
            vec!["echo", "Hello, World!", "a b"]
        );
    }

    #[test]
    fn split_args_handles_escaped_quote() {
        assert_eq!(
            split_args(r#"echo "say \"hi\"""#).unwrap(),
            vec!["echo", "say \"hi\""]
        );
    }

    #[test]
    fn split_args_reports_unclosed_quote() {
        assert!(split_args("echo \"oops").is_err());
        assert!(split_args("echo 'oops").is_err());
    }

    #[test]
    fn split_args_empty_line() {
        assert!(split_args("   ").unwrap().is_empty());
    }
}

#[cfg(test)]
mod check_tests {
    use crate::dispatcher::siderunner::etc::check_script_file;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("side-check-test-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn check_accepts_valid_script_and_counts_statements() {
        let dir = temp_dir("valid");
        let script = dir.join("ok.side");
        std::fs::write(&script, "set x = 1;\nprint $x;\n").unwrap();
        let report = check_script_file(script.to_str().unwrap()).unwrap();
        assert_eq!(report.statements, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_reports_syntax_error_with_line() {
        let dir = temp_dir("syntax");
        let script = dir.join("bad.side");
        std::fs::write(&script, "set x = 1;\nif [ true ] {\n").unwrap();
        let err = check_script_file(script.to_str().unwrap()).unwrap_err();
        assert!(err.contains(":2:"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_reports_error_inside_module_file() {
        let dir = temp_dir("module");
        std::fs::create_dir_all(dir.join(".venv")).unwrap();
        std::fs::write(
            dir.join(".venv").join("broken.side"),
            "fn f [] {\n    return 1 +;\n}\n",
        )
        .unwrap();
        let script = dir.join("main.side");
        std::fs::write(&script, "#include super::broken\nprint 1;\n").unwrap();
        let err = check_script_file(script.to_str().unwrap()).unwrap_err();
        assert!(err.contains("broken.side"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
