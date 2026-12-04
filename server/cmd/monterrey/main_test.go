package main

import (
	"context"
	"io"
	"log/slog"
	"path/filepath"
	"testing"

	"monterrey/server/internal/auth"
	"monterrey/server/internal/store"
)

func TestBootstrapAdmin(t *testing.T) {
	ctx := context.Background()
	st, err := store.Open(ctx, filepath.Join(t.TempDir(), "m.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()
	log := slog.New(slog.NewTextHandler(io.Discard, nil))

	if err := bootstrapAdmin(ctx, st, "x", "root", log); err == nil {
		t.Fatal("an invalid username was accepted")
	}
	// A short password is the operator's explicit choice: allowed (with a warning).
	if err := bootstrapAdmin(ctx, st, "root", "root", log); err != nil {
		t.Fatal(err)
	}
	u, err := st.UserByName(ctx, "root")
	if err != nil || !u.IsAdmin {
		t.Fatalf("root admin: %+v, %v", u, err)
	}
	if !auth.VerifyPassword("root", u.PasswordHash) {
		t.Fatal("password root does not verify")
	}
	// Restarting with other settings never touches existing accounts.
	if err := bootstrapAdmin(ctx, st, "other", "another password", log); err != nil {
		t.Fatal(err)
	}
	if _, err := st.UserByName(ctx, "other"); err == nil {
		t.Fatal("a second bootstrap admin was created")
	}
	if u, err = st.UserByName(ctx, "root"); err != nil || !auth.VerifyPassword("root", u.PasswordHash) {
		t.Fatal("existing admin changed")
	}
}
