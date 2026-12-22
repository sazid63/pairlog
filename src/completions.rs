//! Tab-completion scripts for bash, zsh, and fish, printed by
//! `pairlog completions <shell>`. They're written out by hand from one table,
//! so there's no extra crate and every shell offers the same things.

/// Each command and the options it takes.
const COMMANDS: &[(&str, &[&str])] = &[
    (
        "add",
        &[
            "--driver",
            "--navigator",
            "--minutes",
            "--summary",
            "--tags",
            "--date",
        ],
    ),
    ("start", &["--driver", "--navigator", "--summary", "--tags"]),
    ("stop", &["--summary", "--tags", "--discard"]),
    ("list", &["--pair", "--since", "--until", "--tag", "--json"]),
    (
        "edit",
        &[
            "--driver",
            "--navigator",
            "--minutes",
            "--summary",
            "--tags",
            "--date",
        ],
    ),
    ("delete", &[]),
    (
        "report",
        &["--pair", "--since", "--until", "--tag", "--summary-only"],
    ),
    ("stats", &["--pair", "--since", "--until", "--tag"]),
    (
        "export",
        &[
            "--format", "--output", "--force", "--pair", "--since", "--until", "--tag",
        ],
    ),
    ("import", &["--dry-run"]),
    ("undo", &[]),
    ("init", &[]),
    ("help", &[]),
    ("completions", &[]),
];

/// Options every command takes.
const GLOBAL: &[&str] = &["--file", "--help"];

pub const SHELLS: &[&str] = &["bash", "zsh", "fish"];

/// The script for `shell`, or `None` if that shell isn't supported.
pub fn script(shell: &str) -> Option<String> {
    match shell {
        "bash" => Some(bash()),
        "zsh" => Some(zsh()),
        "fish" => Some(fish()),
        _ => None,
    }
}

fn command_names() -> String {
    COMMANDS
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>()
        .join(" ")
}

fn bash() -> String {
    let mut cases = String::new();
    for (name, options) in COMMANDS {
        let mut words: Vec<&str> = options.to_vec();
        words.extend_from_slice(GLOBAL);
        cases.push_str(&format!(
            "        {name}) opts=\"{}\" ;;\n",
            words.join(" ")
        ));
    }
    format!(
        r#"# pairlog bash completion. Load it with:
#   eval "$(pairlog completions bash)"
_pairlog() {{
    local cur prev command opts word
    cur="${{COMP_WORDS[COMP_CWORD]}}"
    prev="${{COMP_WORDS[COMP_CWORD-1]}}"

    case "$prev" in
        --format) COMPREPLY=($(compgen -W "csv json" -- "$cur")); return ;;
        --date) COMPREPLY=($(compgen -W "today yesterday" -- "$cur")); return ;;
        --file|--output) COMPREPLY=($(compgen -f -- "$cur")); return ;;
        --driver|--navigator|--minutes|--summary|--tags|--pair|--since|--until|--tag) return ;;
    esac

    # The command is the first word that isn't an option or an option's value.
    command=""
    local skip=""
    for word in "${{COMP_WORDS[@]:1:COMP_CWORD-1}}"; do
        if [[ -n "$skip" ]]; then skip=""; continue; fi
        case "$word" in
            {value_flags}) skip=1 ;;
            -*) ;;
            *) command="$word"; break ;;
        esac
    done

    if [[ -z "$command" ]]; then
        COMPREPLY=($(compgen -W "{commands} {global} --version" -- "$cur"))
        return
    fi
    case "$command" in
{cases}        *) opts="" ;;
    esac
    case "$command" in
        help) [[ "$cur" != -* ]] && opts="$opts {commands}" ;;
        completions) [[ "$cur" != -* ]] && opts="$opts {shells}" ;;
        import) [[ "$cur" != -* ]] && {{ COMPREPLY=($(compgen -f -- "$cur")); return; }} ;;
    esac
    COMPREPLY=($(compgen -W "$opts" -- "$cur"))
}}
complete -F _pairlog pairlog
"#,
        commands = command_names(),
        global = GLOBAL.join(" "),
        shells = SHELLS.join(" "),
        value_flags = crate::VALUE_FLAGS.join("|"),
    )
}

fn zsh() -> String {
    let mut cases = String::new();
    for (name, options) in COMMANDS {
        let mut words: Vec<&str> = options.to_vec();
        words.extend_from_slice(GLOBAL);
        cases.push_str(&format!("        {name}) opts=({}) ;;\n", words.join(" ")));
    }
    format!(
        r#"#compdef pairlog
# pairlog zsh completion. Load it with:
#   source <(pairlog completions zsh)
# or save it as _pairlog in a folder on $fpath.
_pairlog() {{
    local -a opts
    local command="" word
    case "${{words[CURRENT-1]}}" in
        --format) compadd csv json; return ;;
        --date) compadd today yesterday; return ;;
        --file|--output) _files; return ;;
        --driver|--navigator|--minutes|--summary|--tags|--pair|--since|--until|--tag) return ;;
    esac
    local skip=""
    for word in "${{(@)words[2,CURRENT-1]}}"; do
        if [[ -n "$skip" ]]; then skip=""; continue; fi
        case "$word" in
            {value_flags}) skip=1 ;;
            -*) ;;
            *) command="$word"; break ;;
        esac
    done
    if [[ -z "$command" ]]; then
        compadd {commands} {global} --version
        return
    fi
    case "$command" in
{cases}        *) opts=() ;;
    esac
    if [[ "${{words[CURRENT]}}" != -* ]]; then
        case "$command" in
            help) compadd {commands} ;;
            completions) compadd {shells} ;;
            import) _files ;;
        esac
    fi
    compadd -- $opts
}}
if [[ "$funcstack[1]" == "_pairlog" ]]; then
    _pairlog "$@"
else
    compdef _pairlog pairlog
fi
"#,
        commands = command_names(),
        global = GLOBAL.join(" "),
        shells = SHELLS.join(" "),
        value_flags = crate::VALUE_FLAGS.join("|"),
    )
}

fn fish() -> String {
    let commands = command_names();
    let mut out = format!(
        "# pairlog fish completion. Load it with:\n\
         #   pairlog completions fish | source\n\
         # or save it as ~/.config/fish/completions/pairlog.fish\n\
         complete -c pairlog -f\n\
         complete -c pairlog -n \"not __fish_seen_subcommand_from {commands}\" -a \"{commands}\"\n\
         complete -c pairlog -l file -r -F -d \"Data file to use\"\n\
         complete -c pairlog -l help -d \"Show help\"\n\
         complete -c pairlog -n \"not __fish_seen_subcommand_from {commands}\" -l version -d \"Show version\"\n\
         complete -c pairlog -n \"__fish_seen_subcommand_from help\" -a \"{commands}\"\n\
         complete -c pairlog -n \"__fish_seen_subcommand_from completions\" -a \"{}\"\n\
         complete -c pairlog -n \"__fish_seen_subcommand_from import\" -F\n",
        SHELLS.join(" ")
    );
    for (name, options) in COMMANDS {
        for option in *options {
            let flag = option.trim_start_matches("--");
            let extra = match flag {
                "format" => " -x -a \"csv json\"",
                "date" => " -x -a \"today yesterday\"",
                "output" => " -r -F",
                "json" | "force" | "discard" | "dry-run" | "summary-only" => "",
                _ => " -x",
            };
            out.push_str(&format!(
                "complete -c pairlog -n \"__fish_seen_subcommand_from {name}\" -l {flag}{extra}\n"
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{script, COMMANDS, SHELLS};

    #[test]
    fn every_shell_offers_every_command() {
        for shell in SHELLS {
            let text = script(shell).unwrap();
            for (name, _) in COMMANDS {
                assert!(text.contains(name), "{shell} is missing {name}");
            }
        }
        assert_eq!(script("tcsh"), None);
    }

    #[test]
    fn the_table_matches_the_commands_in_the_help() {
        let usage = crate::USAGE.split("COMMANDS:").nth(1).unwrap();
        let listed = usage.split("\n\n").next().unwrap();
        for line in listed.lines().filter(|line| !line.trim().is_empty()) {
            let name = line.split_whitespace().next().unwrap();
            assert!(
                COMMANDS.iter().any(|(command, _)| *command == name),
                "{name} is in the help but has no completions"
            );
        }
    }
}
