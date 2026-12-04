package store

import (
	"context"
	"database/sql"
	"errors"
)

type Token struct {
	ID         int64  `json:"id"`
	UserID     int64  `json:"-"`
	Kind       string `json:"kind"` // device | session
	Name       string `json:"name"`
	Platform   string `json:"platform"`
	CreatedAt  int64  `json:"createdAt"`
	LastUsedAt *int64 `json:"lastUsedAt,omitempty"`
	ExpiresAt  *int64 `json:"expiresAt,omitempty"`
}

// CreateToken stores the hash of a new secret.
func (s *Store) CreateToken(ctx context.Context, userID int64, kind, hash, name, platform string, expiresAt *int64) (*Token, error) {
	now := s.nowUnix()
	res, err := s.DB.ExecContext(ctx, `INSERT INTO tokens (user_id, kind, token_hash, name, platform, created_at, last_used_at, expires_at)
		VALUES (?, ?, ?, ?, ?, ?, ?, ?)`, userID, kind, hash, name, platform, now, now, expiresAt)
	if err != nil {
		return nil, err
	}
	id, _ := res.LastInsertId()
	return &Token{ID: id, UserID: userID, Kind: kind, Name: name, Platform: platform, CreatedAt: now, LastUsedAt: &now, ExpiresAt: expiresAt}, nil
}

// Authenticate resolves a token hash to its (enabled) user and token, and bumps last_used_at.
func (s *Store) Authenticate(ctx context.Context, hash string) (*User, *Token, error) {
	now := s.nowUnix()
	var t Token
	err := s.DB.QueryRowContext(ctx, `SELECT t.id, t.user_id, t.kind, t.name, t.platform, t.created_at, t.last_used_at, t.expires_at
		FROM tokens t JOIN users u ON u.id = t.user_id
		WHERE t.token_hash = ? AND t.revoked_at IS NULL AND (t.expires_at IS NULL OR t.expires_at > ?) AND u.disabled = 0`,
		hash, now).Scan(&t.ID, &t.UserID, &t.Kind, &t.Name, &t.Platform, &t.CreatedAt, &t.LastUsedAt, &t.ExpiresAt)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil, ErrNotFound
	}
	if err != nil {
		return nil, nil, err
	}
	// Coarse last-used tracking: at most one write per minute per token.
	if t.LastUsedAt == nil || now-*t.LastUsedAt > 60 {
		_, _ = s.DB.ExecContext(ctx, `UPDATE tokens SET last_used_at = ? WHERE id = ?`, now, t.ID)
		t.LastUsedAt = &now
	}
	u, err := s.User(ctx, t.UserID)
	if err != nil {
		return nil, nil, err
	}
	return u, &t, nil
}

// Tokens lists a user's active tokens.
func (s *Store) Tokens(ctx context.Context, userID int64) ([]Token, error) {
	rows, err := s.DB.QueryContext(ctx, `SELECT id, user_id, kind, name, platform, created_at, last_used_at, expires_at FROM tokens
		WHERE user_id = ? AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at > ?) ORDER BY COALESCE(last_used_at, created_at) DESC`,
		userID, s.nowUnix())
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	out := []Token{}
	for rows.Next() {
		var t Token
		if err := rows.Scan(&t.ID, &t.UserID, &t.Kind, &t.Name, &t.Platform, &t.CreatedAt, &t.LastUsedAt, &t.ExpiresAt); err != nil {
			return nil, err
		}
		out = append(out, t)
	}
	return out, rows.Err()
}

// RevokeToken revokes one of the user's tokens.
func (s *Store) RevokeToken(ctx context.Context, userID, tokenID int64) error {
	res, err := s.DB.ExecContext(ctx, `UPDATE tokens SET revoked_at = ? WHERE id = ? AND user_id = ? AND revoked_at IS NULL`, s.nowUnix(), tokenID, userID)
	if err != nil {
		return err
	}
	if n, _ := res.RowsAffected(); n == 0 {
		return ErrNotFound
	}
	return nil
}
