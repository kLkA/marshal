//! Writes the script that completes the commands and flags of a program in a shell. The script holds the whole list, so it
//! never starts the program and never calls a service.

use crate::flags;
use marshal_protocol::text::quote as quoted;

/// The shells that [`script`] knows.
pub const SHELLS: [&str; 3] = ["bash", "zsh", "fish"];

/// One command. A name of two words, such as "plan send", is completed word by word.
#[derive(Clone, Debug, Default)]
pub struct Command {
    pub name: String,
    pub help: String,
    pub flags: Vec<Flag>,
    /// The values of the argument.
    pub words: Vec<&'static str>,
    /// The argument is the name of a file or a folder.
    pub file: bool,
}

/// One flag of a command.
#[derive(Clone, Debug, Default)]
pub struct Flag {
    pub name: String,
    pub help: String,
    /// The next word is the value of the flag. `words` and `file` describe it.
    pub value: bool,
    pub words: Vec<&'static str>,
    pub file: bool,
}

impl Flag {
    /// Describes a flag of the command line. The value is a file when the usage says so: with a name in back quotes, or
    /// with its first word.
    pub(crate) fn of(flag: &flags::Flag, words: Vec<&'static str>) -> Self {
        let (kind, help) = flag.value_and_usage();
        let is_file = |text: &str| ["file", "folder", "directory"].contains(&text);
        let value = !flag.is_switch();
        let file = value && (is_file(kind) || is_file(help.split(' ').next().unwrap_or_default()));
        Flag { name: flag.name.into(), value, words, file, help }
    }

    fn dashed(&self) -> String {
        format!("{}{}", if self.name.len() == 1 { "-" } else { "--" }, self.name)
    }
}

/// Returns the script for a shell. The flags in `root` stand before a command.
pub fn script(shell: &str, program: &str, root: &[Flag], commands: &[Command]) -> Result<String, String> {
    let script = Script::new(program, root, commands);
    match shell {
        "bash" => Ok(script.bash()),
        "zsh" => Ok(script.zsh()),
        "fish" => Ok(script.fish()),
        _ => Err(format!("there is no completion for {}; use one of: {}", quoted(shell), SHELLS.join(", "))),
    }
}

/// A point of the command line: before a command, after the first word of a group, or after a whole command.
struct Place {
    name: String,
    /// Words with their help.
    words: Vec<(String, String)>,
    flags: Vec<Flag>,
    file: bool,
}

struct Script<'a> {
    program: &'a str,
    function: String,
    places: Vec<Place>,
}

/// Puts a text into single quotes.
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

fn fish_quote(text: &str) -> String {
    format!("'{}'", text.replace('\\', r"\\").replace('\'', r"\'"))
}

/// Returns an item of `_describe`: a name, a colon and its text.
fn described(name: &str, help: &str) -> String {
    let colon = if help.is_empty() { "" } else { ":" };
    quote(&format!("{}{colon}{help}", name.replace(':', r"\:")))
}

fn with_help(flags: &[Flag]) -> Vec<Flag> {
    let mut flags: Vec<Flag> = flags.iter().filter(|flag| flag.name != "help" && flag.name != "h").cloned().collect();
    flags.push(Flag { name: "help".into(), help: "print the help".into(), ..Default::default() });
    flags
}

fn joined(flags: &[Flag], between: &str) -> String {
    flags.iter().map(Flag::dashed).collect::<Vec<_>>().join(between)
}

/// Splits the name of a place into the place before it and the last word.
fn step(name: &str) -> (&str, &str) {
    name.split_once(' ').unwrap_or(("", name))
}

impl<'a> Script<'a> {
    fn new(program: &'a str, root: &[Flag], commands: &[Command]) -> Self {
        let place = |name: &str, flags: &[Flag]| Place {
            name: name.into(),
            words: Vec::new(),
            flags: with_help(flags),
            file: false,
        };
        let mut places = vec![place("", root)];
        for command in commands {
            let word = |name: &str| (name.to_string(), command.help.clone());
            if let Some((first, second)) = command.name.split_once(' ') {
                let known = places.iter().position(|place| place.name == first);
                let at = known.unwrap_or_else(|| {
                    places[0].words.push((first.into(), format!("the {first} commands")));
                    places.push(place(first, &[]));
                    places.len() - 1
                });
                places[at].words.push(word(second));
            } else {
                places[0].words.push(word(&command.name));
            }
            let mut own = place(&command.name, &command.flags);
            own.words = command.words.iter().map(|word| (word.to_string(), String::new())).collect();
            own.file = command.file;
            places.push(own);
        }
        places[0].words.push(("help".into(), "explain a command".into()));
        Script { program, function: format!("_{}", program.replace('-', "_")), places }
    }

    /// Returns each flag with a value once.
    fn values(&self) -> Vec<Flag> {
        let mut out: Vec<Flag> = Vec::new();
        for flag in self.places.iter().flat_map(|place| &place.flags) {
            if flag.value && !out.iter().any(|known| known.name == flag.name) {
                out.push(flag.clone());
            }
        }
        out
    }

    /// Writes the assignment of the known values of a flag. Two commands can have a flag with one name and different
    /// values.
    fn words(&self, name: &str, assign: impl Fn(&[&str]) -> String) -> String {
        let mut out = String::from("case $place in");
        for place in &self.places {
            for flag in place.flags.iter().filter(|flag| flag.name == name && !flag.words.is_empty()) {
                out += &format!(" {}) {} ;;", quote(&place.name), assign(&flag.words));
            }
        }
        out + " esac"
    }

    /// Writes the loop that finds the place. bash and zsh differ only in the names of the words.
    fn find(&self, first: usize, words: &str, current: &str) -> String {
        let mut out = format!(
            "    for ((i = {first}; i < {current}; i++)); do\n        word=${{{words}[i]}}\n        case $word in\n"
        );
        let values = joined(&self.values(), "|");
        if !values.is_empty() {
            out += &format!("            {values}) ((i++)); [[ ${{{words}[i]}} == '=' ]] && ((i++)); continue ;;\n");
        }
        let steps: Vec<String> = self.places[1..]
            .iter()
            .map(|place| {
                let (before, word) = step(&place.name);
                format!("'{before}|{word}'")
            })
            .collect();
        out += "            =) ((i++)); continue ;;\n            -*|help) continue ;;\n        esac\n";
        out += &format!(
            "        case \"$place|$word\" in\n            {}) place=\"${{place:+$place }}$word\" ;;\n        esac\n    done\n",
            steps.join("|")
        );
        out
    }

    fn bash(&self) -> String {
        let (program, function) = (self.program, &self.function);
        let mut out = format!(
            r#"# Completion of {program} for bash. For this shell:
#   eval "$({program} completion bash)"
# For every shell, put that line into ~/.bashrc.
{function}() {{
    local place="" word i list="" flags="" files="" cur=${{COMP_WORDS[COMP_CWORD]}} prev=${{COMP_WORDS[COMP_CWORD-1]}}
    COMPREPLY=()
    if [[ $cur == '=' ]]; then
        cur="" prev=${{COMP_WORDS[COMP_CWORD-1]}}
    elif [[ $prev == '=' && COMP_CWORD -gt 2 ]]; then
        prev=${{COMP_WORDS[COMP_CWORD-2]}}
    fi
"#
        );
        out += &self.find(1, "COMP_WORDS", "COMP_CWORD");
        out += "    case $prev in\n";
        for flag in self.values() {
            let action = if flag.file {
                "files=yes".to_string()
            } else if flag.words.is_empty() {
                "return".to_string()
            } else {
                self.words(&flag.name, |words| format!("list={}", quote(&words.join(" "))))
            };
            out += &format!("        {}) {action} ;;\n", flag.dashed());
        }
        out += "        *)\n            case $place in\n";
        for place in &self.places {
            let names: Vec<&str> = place.words.iter().map(|(name, _)| name.as_str()).collect();
            let (list, flags) = (quote(&names.join(" ")), quote(&joined(&place.flags, " ")));
            let files = if place.file { " files=yes" } else { "" };
            out += &format!("                {}) list={list} flags={flags}{files} ;;\n", quote(&place.name));
        }
        out + &format!(
            r#"            esac
            [[ $cur == -* ]] && list=$flags files=""
            ;;
    esac
    if [[ -n $files ]]; then
        compopt -o filenames 2>/dev/null
        while IFS= read -r word; do COMPREPLY+=("$word"); done < <(compgen -f -- "$cur")
        return
    fi
    while IFS= read -r word; do COMPREPLY+=("$word"); done < <(compgen -W "$list" -- "$cur")
}}
complete -F {function} {program}
"#
        )
    }

    fn zsh(&self) -> String {
        let (program, function) = (self.program, &self.function);
        let mut out = format!(
            r#"#compdef {program}
# Completion of {program} for zsh. For this shell, after compinit:
#   source <({program} completion zsh)
# For every shell, put that line into ~/.zshrc after compinit, or save the output as _{program} in a folder of $fpath.
{function}() {{
    local place="" word files="" prev=${{words[CURRENT-1]}}
    local -i i
    local -a list flags
"#
        );
        out += &self.find(2, "words", "CURRENT");
        out += "    case $prev in\n";
        for flag in self.values() {
            let action = if flag.file {
                "_files".to_string()
            } else if flag.words.is_empty() {
                "_message value".to_string()
            } else {
                self.words(&flag.name, |words| format!("list=({})", words.join(" "))) + "; _describe value list"
            };
            out += &format!("        {}) {action}; return ;;\n", flag.dashed());
        }
        out += "    esac\n    case $place in\n";
        for place in &self.places {
            out += &format!("        {})\n            list=(", quote(&place.name));
            for (name, help) in &place.words {
                out += &format!("\n                {}", described(name, help));
            }
            out += ")\n            flags=(";
            for flag in &place.flags {
                out += &format!("\n                {}", described(&flag.dashed(), &flag.help));
            }
            out += ")\n";
            if place.file {
                out += "            files=yes\n";
            }
            out += "            ;;\n";
        }
        out + &format!(
            r#"    esac
    if [[ ${{words[CURRENT]}} == -* ]]; then
        _describe -o flag flags
        return
    fi
    (( ${{#list}} )) && _describe word list
    [[ -n $files ]] && _files
}}
if [[ ${{funcstack[1]}} == {function} || ${{funcstack[1]}} == _{program} ]]; then
    {function} "$@"
else
    compdef {function} {program}
fi
"#
        )
    }

    fn fish(&self) -> String {
        let (program, function) = (self.program, &self.function);
        let mut out = format!(
            r#"# Completion of {program} for fish. For this shell:
#   {program} completion fish | source
# For every shell: {program} completion fish > ~/.config/fish/completions/{program}.fish
function _{function}_place
    set -l tokens (commandline -opc)
    set -e tokens[1]
    set -l place ''
    set -l skip no
    for word in $tokens
        if test $skip = yes
            set skip no
            continue
        end
        switch $word
"#
        );
        let values = joined(&self.values(), " ");
        if !values.is_empty() {
            out += &format!("            case {values}\n                set skip yes\n");
        }
        out += "            case '-*' help\n            case '*'\n                switch \"$place|$word\"\n";
        for place in &self.places[1..] {
            let (before, word) = step(&place.name);
            out += &format!(
                "                    case '{before}|{word}'\n                        set place '{}'\n",
                place.name
            );
        }
        out += &format!(
            r#"                end
        end
    end
    echo $place
end
function _{function}_at
    test (_{function}_place) = "$argv[1]"
end
complete -c {program} -f
"#
        );
        for place in &self.places {
            let at = format!("complete -c {program} -n \"_{function}_at '{}'\"", place.name);
            for (name, help) in &place.words {
                out += &format!("{at} -a {name} -d {}\n", fish_quote(help));
            }
            if place.file {
                out += &format!("{at} -F\n");
            }
            for flag in &place.flags {
                let kind = if flag.name.len() == 1 { "-s" } else { "-l" };
                let value = if flag.file {
                    " -r -F".to_string()
                } else if flag.value && !flag.words.is_empty() {
                    format!(" -x -a {}", fish_quote(&flag.words.join(" ")))
                } else {
                    String::from(if flag.value { " -x" } else { "" })
                };
                out += &format!("{at} {kind} {}{value} -d {}\n", flag.name, fish_quote(&flag.help));
            }
        }
        out
    }
}
