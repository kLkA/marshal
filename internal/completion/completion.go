// Package completion writes the script that completes the commands and flags of a program in a shell. The
// script holds the whole list, so it never starts the program and never calls a service.
package completion

import (
	"flag"
	"fmt"
	"io"
	"slices"
	"strings"
)

// Shells are the shells that Script knows.
var Shells = []string{"bash", "zsh", "fish"}

// Command is one command. A name of two words, such as "plan send", is completed word by word.
type Command struct {
	Name, Help string
	Flags      []Flag
	// Words are the values of the argument. File says that it is the name of a file or a folder.
	Words []string
	File  bool
}

// Flag is one flag of a command.
type Flag struct {
	Name, Help string
	// Value says that the next word is the value of the flag. Words and File describe it.
	Value bool
	Words []string
	File  bool
}

// Flags returns the flags of a set, and words has the known values of some flags. The value of a flag is a
// file when its usage says so: with a name in back quotes, such as `file`, or with its first word.
func Flags(fs *flag.FlagSet, words map[string][]string) []Flag {
	var out []Flag
	fs.VisitAll(func(f *flag.Flag) {
		kind, text := flag.UnquoteUsage(f)
		first, _, _ := strings.Cut(text, " ")
		b, ok := f.Value.(interface{ IsBoolFlag() bool })
		value := !ok || !b.IsBoolFlag()
		out = append(out, Flag{Name: f.Name, Help: text, Value: value, Words: words[f.Name],
			File: value && (isFile(kind) || isFile(first))})
	})
	return out
}

func isFile(s string) bool { return slices.Contains([]string{"file", "folder", "directory"}, s) }

// Script returns the script for a shell. The flags in root stand before a command.
func Script(shell, program string, root []Flag, commands []Command) (string, error) {
	s := newScript(program, root, commands)
	var b strings.Builder
	switch shell {
	case "bash":
		s.bash(&b)
	case "zsh":
		s.zsh(&b)
	case "fish":
		s.fish(&b)
	default:
		return "", fmt.Errorf("there is no completion for %q; use one of: %s", shell, strings.Join(Shells, ", "))
	}
	return b.String(), nil
}

// place is a point of the command line: before a command, after the first word of a group, or after a
// whole command.
type place struct {
	name  string
	words []word
	flags []Flag
	file  bool
}

type word struct{ name, help string }

type script struct {
	program, function string
	places            []place
}

func newScript(program string, root []Flag, commands []Command) script {
	s := script{program: program, function: "_" + strings.ReplaceAll(program, "-", "_")}
	s.places = []place{{flags: withHelp(root)}}
	at := func(name string) int { return slices.IndexFunc(s.places, func(p place) bool { return p.name == name }) }
	for _, c := range commands {
		first, second, two := strings.Cut(c.Name, " ")
		if two {
			if at(first) < 0 {
				s.places[0].words = append(s.places[0].words, word{first, "the " + first + " commands"})
				s.places = append(s.places, place{name: first, flags: withHelp(nil)})
			}
			g := &s.places[at(first)]
			g.words = append(g.words, word{second, c.Help})
		} else {
			s.places[0].words = append(s.places[0].words, word{c.Name, c.Help})
		}
		p := place{name: c.Name, flags: withHelp(c.Flags), file: c.File}
		for _, w := range c.Words {
			p.words = append(p.words, word{name: w})
		}
		s.places = append(s.places, p)
	}
	s.places[0].words = append(s.places[0].words, word{"help", "explain a command"})
	return s
}

func withHelp(flags []Flag) []Flag {
	flags = slices.DeleteFunc(slices.Clone(flags), func(f Flag) bool { return f.Name == "help" || f.Name == "h" })
	return append(flags, Flag{Name: "help", Help: "print the help"})
}

func (f Flag) dashed() string {
	if len(f.Name) == 1 {
		return "-" + f.Name
	}
	return "--" + f.Name
}

// values returns each flag with a value once.
func (s script) values() []Flag {
	var out []Flag
	for _, p := range s.places {
		for _, f := range p.flags {
			if f.Value && !slices.ContainsFunc(out, func(o Flag) bool { return o.Name == f.Name }) {
				out = append(out, f)
			}
		}
	}
	return out
}

// words writes the assignment of the known values of a flag. Two commands can have a flag with one name and
// different values.
func (s script) words(name string, assign func([]string) string) string {
	var b strings.Builder
	for _, p := range s.places {
		for _, f := range p.flags {
			if f.Name == name && len(f.Words) > 0 {
				fmt.Fprintf(&b, " %s) %s ;;", quote(p.name), assign(f.Words))
			}
		}
	}
	return "case $place in" + b.String() + " esac"
}

func (s script) valueNames(between string) string {
	var out []string
	for _, f := range s.values() {
		out = append(out, f.dashed())
	}
	return strings.Join(out, between)
}

// steps returns the pairs of a place and a word that lead to another place, such as "plan|send".
func (s script) steps() []string {
	var out []string
	for _, p := range s.places[1:] {
		first, second, two := strings.Cut(p.name, " ")
		if !two {
			first, second = "", p.name
		}
		out = append(out, "'"+first+"|"+second+"'")
	}
	return out
}

func quote(s string) string { return "'" + strings.ReplaceAll(s, "'", `'\''`) + "'" }

func names(words []word) string {
	var out []string
	for _, w := range words {
		out = append(out, w.name)
	}
	return strings.Join(out, " ")
}

func flagNames(flags []Flag) string {
	var out []string
	for _, f := range flags {
		out = append(out, f.dashed())
	}
	return strings.Join(out, " ")
}

// find writes the loop that finds the place. bash and zsh differ only in the names of the words.
func (s script) find(w io.Writer, first int, words, current string) {
	fmt.Fprintf(w, "    for ((i = %d; i < %s; i++)); do\n        word=${%s[i]}\n        case $word in\n", first, current, words)
	if v := s.valueNames("|"); v != "" {
		fmt.Fprintf(w, "            %s) ((i++)); [[ ${%s[i]} == '=' ]] && ((i++)); continue ;;\n", v, words)
	}
	fmt.Fprintf(w, "            =) ((i++)); continue ;;\n            -*|help) continue ;;\n        esac\n")
	fmt.Fprintf(w, "        case \"$place|$word\" in\n            %s) place=\"${place:+$place }$word\" ;;\n        esac\n    done\n", strings.Join(s.steps(), "|"))
}

func (s script) bash(w io.Writer) {
	fmt.Fprintf(w, `# Completion of %[1]s for bash. For this shell:
#   eval "$(%[1]s completion bash)"
# For every shell, put that line into ~/.bashrc.
%[2]s() {
    local place="" word i list="" flags="" files="" cur=${COMP_WORDS[COMP_CWORD]} prev=${COMP_WORDS[COMP_CWORD-1]}
    COMPREPLY=()
    if [[ $cur == '=' ]]; then
        cur="" prev=${COMP_WORDS[COMP_CWORD-1]}
    elif [[ $prev == '=' && COMP_CWORD -gt 2 ]]; then
        prev=${COMP_WORDS[COMP_CWORD-2]}
    fi
`, s.program, s.function)
	s.find(w, 1, "COMP_WORDS", "COMP_CWORD")
	fmt.Fprint(w, "    case $prev in\n")
	for _, f := range s.values() {
		switch {
		case f.File:
			fmt.Fprintf(w, "        %s) files=yes ;;\n", f.dashed())
		case len(f.Words) > 0:
			fmt.Fprintf(w, "        %s) %s ;;\n", f.dashed(), s.words(f.Name, func(l []string) string { return "list=" + quote(strings.Join(l, " ")) }))
		default:
			fmt.Fprintf(w, "        %s) return ;;\n", f.dashed())
		}
	}
	fmt.Fprint(w, "        *)\n            case $place in\n")
	for _, p := range s.places {
		fmt.Fprintf(w, "                %s) list=%s flags=%s", quote(p.name), quote(names(p.words)), quote(flagNames(p.flags)))
		if p.file {
			fmt.Fprint(w, " files=yes")
		}
		fmt.Fprint(w, " ;;\n")
	}
	fmt.Fprintf(w, `            esac
            [[ $cur == -* ]] && list=$flags files=""
            ;;
    esac
    if [[ -n $files ]]; then
        compopt -o filenames 2>/dev/null
        while IFS= read -r word; do COMPREPLY+=("$word"); done < <(compgen -f -- "$cur")
        return
    fi
    while IFS= read -r word; do COMPREPLY+=("$word"); done < <(compgen -W "$list" -- "$cur")
}
complete -F %s %s
`, s.function, s.program)
}

// described returns the items of _describe: a name, a colon and its text.
func described(name, help string) string {
	name = strings.ReplaceAll(name, ":", `\:`)
	if help != "" {
		name += ":" + help
	}
	return quote(name)
}

func (s script) zsh(w io.Writer) {
	fmt.Fprintf(w, `#compdef %[1]s
# Completion of %[1]s for zsh. For this shell, after compinit:
#   source <(%[1]s completion zsh)
# For every shell, put that line into ~/.zshrc after compinit, or save the output as _%[1]s in a folder of $fpath.
%[2]s() {
    local place="" word files="" prev=${words[CURRENT-1]}
    local -i i
    local -a list flags
`, s.program, s.function)
	s.find(w, 2, "words", "CURRENT")
	fmt.Fprint(w, "    case $prev in\n")
	for _, f := range s.values() {
		switch {
		case f.File:
			fmt.Fprintf(w, "        %s) _files; return ;;\n", f.dashed())
		case len(f.Words) > 0:
			fmt.Fprintf(w, "        %s) %s; _describe value list; return ;;\n", f.dashed(), s.words(f.Name, func(l []string) string { return "list=(" + strings.Join(l, " ") + ")" }))
		default:
			fmt.Fprintf(w, "        %s) _message value; return ;;\n", f.dashed())
		}
	}
	fmt.Fprint(w, "    esac\n    case $place in\n")
	for _, p := range s.places {
		fmt.Fprintf(w, "        %s)\n            list=(", quote(p.name))
		for _, x := range p.words {
			fmt.Fprintf(w, "\n                %s", described(x.name, x.help))
		}
		fmt.Fprint(w, ")\n            flags=(")
		for _, f := range p.flags {
			fmt.Fprintf(w, "\n                %s", described(f.dashed(), f.Help))
		}
		fmt.Fprint(w, ")\n")
		if p.file {
			fmt.Fprint(w, "            files=yes\n")
		}
		fmt.Fprint(w, "            ;;\n")
	}
	fmt.Fprintf(w, `    esac
    if [[ ${words[CURRENT]} == -* ]]; then
        _describe -o flag flags
        return
    fi
    (( ${#list} )) && _describe word list
    [[ -n $files ]] && _files
}
if [[ ${funcstack[1]} == %[2]s || ${funcstack[1]} == _%[1]s ]]; then
    %[2]s "$@"
else
    compdef %[2]s %[1]s
fi
`, s.program, s.function)
}

func fishQuote(s string) string {
	return "'" + strings.NewReplacer(`\`, `\\`, "'", `\'`).Replace(s) + "'"
}

func (s script) fish(w io.Writer) {
	fmt.Fprintf(w, `# Completion of %[1]s for fish. For this shell:
#   %[1]s completion fish | source
# For every shell: %[1]s completion fish > ~/.config/fish/completions/%[1]s.fish
function _%[2]s_place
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
`, s.program, s.function)
	if v := s.valueNames(" "); v != "" {
		fmt.Fprintf(w, "            case %s\n                set skip yes\n", v)
	}
	fmt.Fprint(w, "            case '-*' help\n            case '*'\n                switch \"$place|$word\"\n")
	for _, p := range s.places[1:] {
		first, second, two := strings.Cut(p.name, " ")
		if !two {
			first, second = "", p.name
		}
		fmt.Fprintf(w, "                    case '%s|%s'\n                        set place '%s'\n", first, second, p.name)
	}
	fmt.Fprintf(w, `                end
        end
    end
    echo $place
end
function _%[2]s_at
    test (_%[2]s_place) = "$argv[1]"
end
complete -c %[1]s -f
`, s.program, s.function)
	for _, p := range s.places {
		at := fmt.Sprintf("complete -c %s -n \"_%s_at '%s'\"", s.program, s.function, p.name)
		for _, x := range p.words {
			fmt.Fprintf(w, "%s -a %s -d %s\n", at, x.name, fishQuote(x.help))
		}
		if p.file {
			fmt.Fprintf(w, "%s -F\n", at)
		}
		for _, f := range p.flags {
			kind := "-l"
			if len(f.Name) == 1 {
				kind = "-s"
			}
			fmt.Fprintf(w, "%s %s %s", at, kind, f.Name)
			switch {
			case f.File:
				fmt.Fprint(w, " -r -F")
			case f.Value && len(f.Words) > 0:
				fmt.Fprintf(w, " -x -a %s", fishQuote(strings.Join(f.Words, " ")))
			case f.Value:
				fmt.Fprint(w, " -x")
			}
			fmt.Fprintf(w, " -d %s\n", fishQuote(f.Help))
		}
	}
}
