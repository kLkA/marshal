// Package lock holds the lock file of a running host. The system frees the lock when the process ends,
// also after a crash.
package lock

import (
	"errors"
	"fmt"
	"os"
	"syscall"
)

const (
	// Suffix makes the name of the lock file from the path of the socket.
	Suffix   = ".lock"
	fileMode = 0o600
)

// Try takes the lock of a socket. Without an error, a nil file means that another process holds it.
// Closing the file frees the lock.
func Try(socket string) (*os.File, error) {
	path := socket + Suffix
	for {
		file, err := os.OpenFile(path, os.O_CREATE|os.O_RDWR, fileMode)
		if err != nil {
			return nil, err
		}
		if err := flock(file); err != nil {
			_ = file.Close()
			if errors.Is(err, syscall.EWOULDBLOCK) {
				return nil, nil
			}
			return nil, fmt.Errorf("lock %s: %w", path, err)
		}
		// Between open and lock another process can remove the file. A lock on it would then protect nothing.
		opened, err := file.Stat()
		if err != nil {
			_ = file.Close()
			return nil, err
		}
		if current, err := os.Stat(path); err == nil && os.SameFile(opened, current) {
			return file, nil
		}
		_ = file.Close()
	}
}
