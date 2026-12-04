package store

import (
	"context"
	"database/sql"
	"errors"
	"sort"
)

// Settings is a user's stored reading settings (JSON) and the client time it was written.
type Settings struct {
	Payload   string // JSON object
	UpdatedAt int64  // Unix ms, 0 when never set
}

// ReaderSettings returns the user's settings, or a zero Settings if none were saved.
func (s *Store) ReaderSettings(ctx context.Context, userID int64) (Settings, error) {
	var st Settings
	err := s.DB.QueryRowContext(ctx, `SELECT payload, updated_at FROM user_settings WHERE user_id = ?`, userID).Scan(&st.Payload, &st.UpdatedAt)
	if errors.Is(err, sql.ErrNoRows) {
		return Settings{}, nil
	}
	return st, err
}

// SaveReaderSettings stores settings if they are newer than what is stored
// (last write wins). It returns the settings now in effect.
func (s *Store) SaveReaderSettings(ctx context.Context, userID int64, payload string, updatedAt int64) (Settings, error) {
	_, err := s.DB.ExecContext(ctx, `INSERT INTO user_settings (user_id, payload, updated_at) VALUES (?, ?, ?)
		ON CONFLICT (user_id) DO UPDATE SET payload = excluded.payload, updated_at = excluded.updated_at
		WHERE excluded.updated_at > user_settings.updated_at`, userID, payload, updatedAt)
	if err != nil {
		return Settings{}, err
	}
	return s.ReaderSettings(ctx, userID)
}

const (
	// DefaultWordsPerMinute is used until enough samples exist.
	DefaultWordsPerMinute = 250.0
	// MinReadingSamples is how many samples are needed before the measured speed is used.
	MinReadingSamples = 10
	readingWindow     = 200 // most recent samples considered
)

// AddReadingSamples records words-per-minute samples (already validated) and
// prunes old ones.
func (s *Store) AddReadingSamples(ctx context.Context, userID int64, wpm []float64) error {
	if len(wpm) == 0 {
		return nil
	}
	now := s.nowUnix()
	return s.tx(ctx, func(tx *sql.Tx) error {
		for _, v := range wpm {
			if _, err := tx.ExecContext(ctx, `INSERT INTO reading_samples (user_id, words_per_minute, recorded_at) VALUES (?, ?, ?)`, userID, v, now); err != nil {
				return err
			}
		}
		_, err := tx.ExecContext(ctx, `DELETE FROM reading_samples WHERE user_id = ? AND id NOT IN
			(SELECT id FROM reading_samples WHERE user_id = ? ORDER BY id DESC LIMIT ?)`, userID, userID, readingWindow)
		return err
	})
}

// ReadingSpeed is the median of the user's recent samples, or the default when
// there are fewer than MinReadingSamples. It also returns the sample count.
func (s *Store) ReadingSpeed(ctx context.Context, userID int64) (float64, int, error) {
	rows, err := s.DB.QueryContext(ctx, `SELECT words_per_minute FROM reading_samples WHERE user_id = ? ORDER BY id DESC LIMIT ?`, userID, readingWindow)
	if err != nil {
		return 0, 0, err
	}
	defer rows.Close()
	var vals []float64
	for rows.Next() {
		var v float64
		if err := rows.Scan(&v); err != nil {
			return 0, 0, err
		}
		vals = append(vals, v)
	}
	if err := rows.Err(); err != nil {
		return 0, 0, err
	}
	if len(vals) < MinReadingSamples {
		return DefaultWordsPerMinute, len(vals), nil
	}
	sort.Float64s(vals)
	mid := len(vals) / 2
	if len(vals)%2 == 1 {
		return vals[mid], len(vals), nil
	}
	return (vals[mid-1] + vals[mid]) / 2, len(vals), nil
}
