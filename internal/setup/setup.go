// Package setup registers the program in the browsers, exports the extension, removes both, and checks
// what is missing.
package setup

import (
	"encoding/json"
	"errors"
	"fmt"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"

	"github.com/klka/marshal/internal/extension"
	"github.com/klka/marshal/internal/lock"
)

const (
	hostDescription  = "marshal native messaging host"
	hostType         = "stdio"
	manifestFile     = extension.HostName + ".json"
	manifestDirMode  = 0o755
	manifestFileMode = 0o644

	ownDir       = "marshal"
	extensionDir = "extension"
	socketSuffix = ".sock"
)

// Paths says where things are on this computer.
type Paths struct {
	// OS is the name of the system as in runtime.GOOS.
	OS string
	// ConfigDir is the folder for application settings, as from os.UserConfigDir.
	ConfigDir string
	// Binary is this program.
	Binary string
	// SocketDir is the folder of the sockets.
	SocketDir string
}

// ExtensionDir is the folder that the person loads into the browser.
func (p Paths) ExtensionDir() string { return filepath.Join(p.ConfigDir, ownDir, extensionDir) }

// The actions on a file.
const (
	ActionWrite  = "write"
	ActionRemove = "remove"
	ActionKeep   = "keep"
)

// File is a file or a folder that install or uninstall touches.
type File struct {
	Action string `json:"action"`
	Path   string `json:"path"`
	Note   string `json:"note,omitempty"`
}

type hostManifest struct {
	Name           string   `json:"name"`
	Description    string   `json:"description"`
	Path           string   `json:"path"`
	Type           string   `json:"type"`
	AllowedOrigins []string `json:"allowed_origins"`
}

func manifestFor(binary string) hostManifest {
	return hostManifest{
		Name:           extension.HostName,
		Description:    hostDescription,
		Path:           binary,
		Type:           hostType,
		AllowedOrigins: []string{extension.OriginPrefix + extension.ID + "/"},
	}
}

// registered returns the program that a manifest names, or an empty text when there is no manifest.
func registered(path string) (string, error) {
	content, err := os.ReadFile(path)
	if errors.Is(err, os.ErrNotExist) {
		return "", nil
	}
	if err != nil {
		return "", err
	}
	var manifest hostManifest
	if err := json.Unmarshal(content, &manifest); err != nil {
		return "", nil
	}
	return manifest.Path, nil
}

// OtherProgramError says that a browser starts another marshal program that exists.
type OtherProgramError struct {
	Path   string
	Binary string
}

func (e OtherProgramError) Error() string {
	return fmt.Sprintf("%s belongs to another program: %s; nothing was written, use --force to replace it", e.Path, e.Binary)
}

// belongsToOther reports whether a manifest names an existing program that is not this one.
func (p Paths) belongsToOther(binary string) bool {
	other, err := os.Stat(binary)
	if err != nil {
		return false
	}
	own, err := os.Stat(p.Binary)
	return err != nil || !os.SameFile(own, other)
}

// Install exports the extension and registers the program in the named browsers, or in all that are in use.
// Without force it writes nothing when one of them starts another program.
func Install(p Paths, names []string, force, dryRun bool) ([]File, error) {
	chosen, err := choose(p, names)
	if err != nil {
		return nil, err
	}
	content, err := json.MarshalIndent(manifestFor(p.Binary), "", "  ")
	if err != nil {
		return nil, err
	}
	files := []File{{Action: ActionWrite, Path: p.ExtensionDir()}}
	manifests := manifestsOf(p, chosen)
	for _, path := range manifests {
		file := File{Action: ActionWrite, Path: path}
		old, err := registered(path)
		if err != nil {
			return nil, err
		}
		if p.belongsToOther(old) && !force {
			return nil, OtherProgramError{Path: path, Binary: old}
		}
		if old != "" && old != p.Binary {
			file.Note = "replaces " + old
		}
		files = append(files, file)
	}
	if dryRun {
		return files, nil
	}
	if _, err := extension.Export(p.ExtensionDir()); err != nil {
		return nil, err
	}
	for _, path := range manifests {
		if err := os.MkdirAll(filepath.Dir(path), manifestDirMode); err != nil {
			return nil, err
		}
		if err := os.WriteFile(path, content, manifestFileMode); err != nil {
			return nil, err
		}
	}
	return files, nil
}

// manifestsOf lists each path once: Brave and Chrome share a folder.
func manifestsOf(p Paths, chosen []browser) []string {
	var paths []string
	for _, b := range chosen {
		for _, path := range b.manifests(p) {
			if !slices.Contains(paths, path) {
				paths = append(paths, path)
			}
		}
	}
	return paths
}

// Uninstall removes what Install and the host wrote. A manifest that names another program that still
// exists stays, and then the extension and the sockets stay too: they belong to that program.
func Uninstall(p Paths, dryRun bool) ([]File, error) {
	files := []File{}
	shared := false
	for _, path := range manifestsOf(p, browsers) {
		binary, err := registered(path)
		if err != nil {
			return files, err
		}
		if _, err := os.Lstat(path); err != nil {
			continue
		}
		if p.belongsToOther(binary) {
			files = append(files, File{Action: ActionKeep, Path: path, Note: "belongs to " + binary})
			shared = true
			continue
		}
		files = append(files, File{Action: ActionRemove, Path: path})
		if !dryRun {
			if err := os.Remove(path); err != nil {
				return files, err
			}
		}
	}
	if shared {
		return files, nil
	}
	if _, err := os.Stat(p.ExtensionDir()); err == nil {
		files = append(files, File{Action: ActionRemove, Path: p.ExtensionDir()})
		if !dryRun {
			if err := extension.Remove(p.ExtensionDir()); err != nil {
				return files, err
			}
		}
	}
	return removeSockets(p, files, dryRun)
}

// removeSockets deletes the sockets and locks of hosts that have ended, and the folder when it is empty.
// The file of a running host stays: without it no command could reach the browser.
func removeSockets(p Paths, files []File, dryRun bool) ([]File, error) {
	entries, err := os.ReadDir(p.SocketDir)
	if errors.Is(err, os.ErrNotExist) {
		return files, nil
	}
	if err != nil {
		return files, err
	}
	sockets := map[string]bool{}
	for _, entry := range entries {
		path := filepath.Join(p.SocketDir, strings.TrimSuffix(entry.Name(), lock.Suffix))
		if strings.HasSuffix(path, socketSuffix) {
			sockets[path] = true
		}
	}
	running := false
	for _, socket := range slices.Sorted(maps.Keys(sockets)) {
		stopped, err := removeSocket(socket, dryRun)
		if err != nil {
			return files, err
		}
		if !stopped {
			running = true
			files = append(files, File{Action: ActionKeep, Path: socket,
				Note: "its browser is running; remove the extension there, then run uninstall again"})
		}
	}
	if running {
		return files, nil
	}
	files = append(files, File{Action: ActionRemove, Path: p.SocketDir})
	if !dryRun {
		// Both folders go only when they are empty.
		_ = os.Remove(p.SocketDir)
		_ = os.Remove(filepath.Dir(p.SocketDir))
	}
	return files, nil
}

// removeSocket reports false when a running host holds the lock.
func removeSocket(socket string, dryRun bool) (bool, error) {
	_, err := os.Stat(socket + lock.Suffix)
	hadLock := err == nil
	if dryRun && !hadLock {
		return true, nil
	}
	held, err := lock.Try(socket)
	if err != nil || held == nil {
		return false, err
	}
	defer held.Close()
	if dryRun {
		return true, nil
	}
	for _, path := range []string{socket, socket + lock.Suffix} {
		if err := os.Remove(path); err != nil && !errors.Is(err, os.ErrNotExist) {
			return false, err
		}
	}
	return true, nil
}
