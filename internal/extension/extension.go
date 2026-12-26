// Package extension carries the files of the browser extension inside the program.
package extension

import (
	"bytes"
	"embed"
	"encoding/json"
	"errors"
	"io/fs"
	"os"
	"path/filepath"
)

const (
	// ID comes from the public key in the manifest, so it is the same on every computer.
	ID = "nlnpomfbfilnajimlcfmnleanckhfnfc"
	// HostName is the name under which the extension asks the browser for the program.
	HostName = "io.github.klka.marshal"
	// OriginPrefix and ID make the origin that the browser gives to the program as its first argument.
	OriginPrefix = "chrome-extension://"

	dirMode  = 0o755
	fileMode = 0o644
)

//go:embed files
var embedded embed.FS

// Version is the version of marshal. It stands in the manifest of the extension, because the browser needs it there,
// and every other part takes it from here.
func Version() string {
	content, err := fs.ReadFile(Files(), "manifest.json")
	if err != nil {
		panic(err)
	}
	var manifest struct {
		Version string `json:"version"`
	}
	if err := json.Unmarshal(content, &manifest); err != nil {
		panic(err)
	}
	return manifest.Version
}

// Files returns the files of the extension.
func Files() fs.FS {
	files, err := fs.Sub(embedded, "files")
	if err != nil {
		panic(err)
	}
	return files
}

// Export writes the files into dir and returns their paths. It leaves other files alone.
func Export(dir string) ([]string, error) {
	if err := os.MkdirAll(dir, dirMode); err != nil {
		return nil, err
	}
	var paths []string
	err := eachFile(func(name string, content []byte) error {
		path := filepath.Join(dir, name)
		paths = append(paths, path)
		return os.WriteFile(path, content, fileMode)
	})
	return paths, err
}

// Current reports whether dir holds the files of this program.
func Current(dir string) (bool, error) {
	current := true
	err := eachFile(func(name string, content []byte) error {
		found, err := os.ReadFile(filepath.Join(dir, name))
		if errors.Is(err, os.ErrNotExist) {
			current = false
			return nil
		}
		current = current && bytes.Equal(found, content)
		return err
	})
	return current, err
}

// Remove deletes the files of the extension from dir, and dir when nothing else is in it.
func Remove(dir string) error {
	err := eachFile(func(name string, _ []byte) error {
		if err := os.Remove(filepath.Join(dir, name)); !errors.Is(err, os.ErrNotExist) {
			return err
		}
		return nil
	})
	if err != nil {
		return err
	}
	_ = os.Remove(dir)
	return nil
}

func eachFile(do func(name string, content []byte) error) error {
	files := Files()
	entries, err := fs.ReadDir(files, ".")
	if err != nil {
		return err
	}
	for _, entry := range entries {
		content, err := fs.ReadFile(files, entry.Name())
		if err != nil {
			return err
		}
		if err := do(entry.Name(), content); err != nil {
			return err
		}
	}
	return nil
}
