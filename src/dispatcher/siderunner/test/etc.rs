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
