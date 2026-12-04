package httpapi

import (
	"bytes"
	"context"
	"encoding/json"
	"net/url"
	"os"
	"path/filepath"
	"testing"
)

func TestAdminUploads(t *testing.T) {
	sample := sampleDir(t)
	fixture := func(rel string) []byte {
		t.Helper()
		data, err := os.ReadFile(filepath.Join(sample, rel))
		if err != nil {
			t.Fatal(err)
		}
		return data
	}
	upload := func(c *client, name string, data []byte, want int) (location string) {
		t.Helper()
		path := "/api/admin/uploads?" + url.Values{"filename": {name}}.Encode()
		res, body := c.request("POST", path, bytes.NewReader(data), "application/octet-stream")
		if res.StatusCode != want {
			t.Fatalf("upload %q: status %d, want %d, %s", name, res.StatusCode, want, body)
		}
		if want != 201 {
			return ""
		}
		var result struct{ ID string }
		if err := json.Unmarshal(body, &result); err != nil || result.ID == "" {
			t.Fatalf("upload result: %s (%v)", body, err)
		}
		if location = res.Header.Get("Location"); location != "/api/books/"+result.ID {
			t.Fatalf("upload Location = %q, book id = %q", location, result.ID)
		}
		return location
	}

	dir := t.TempDir()
	app := newAppWithUploadDir(t, true, nil, dir)
	admin := app.setupAdmin()
	admin.json("POST", "/api/admin/users", map[string]string{"username": "reader", "password": pw}, 201, nil)
	reader := app.device("reader", pw)
	var libs []struct {
		Name     string
		Writable bool
	}
	admin.json("GET", "/api/admin/libraries", nil, 200, &libs)
	if len(libs) != 2 || libs[0].Writable || libs[1].Name != "Uploads" || !libs[1].Writable {
		t.Fatalf("admin libraries: %+v", libs)
	}

	epub := fixture("Books/edith-wharton_the-age-of-innocence.epub")
	comic := fixture("Comics/Sample Series/Sample Series 002.cbz")
	upload(&client{app: app}, "book.epub", epub, 401)
	upload(reader, "book.epub", epub, 403)
	admin.csrf = false
	upload(admin, "book.epub", epub, 403)
	admin.csrf = true
	upload(admin, "../bad.epub", epub, 400)
	upload(admin, "broken.cbz", []byte("broken comic"), 422)
	upload(admin, "Already indexed.epub", fixture("Books/jane-austen_persuasion.epub"), 409)
	book := upload(admin, "Book.epub", epub, 201)
	upload(admin, "Renamed.epub", epub, 409)
	upload(admin, "Book.epub", fixture("Books/charlotte-bronte_jane-eyre.epub"), 409)
	cbz := upload(admin, "Comic.CBZ", comic, 201)
	for location, format := range map[string]string{book: "epub", cbz: "cbz"} {
		var detail struct {
			Format string
			File   struct{ Library string }
		}
		reader.json("GET", location, nil, 200, &detail)
		if detail.Format != format || detail.File.Library != "Uploads" {
			t.Fatalf("uploaded book details: %+v", detail)
		}
	}
	root, _ := app.sc.UploadRoot()
	stats, err := app.sc.Scan(context.Background(), root.ID)
	if err != nil || stats.Unchanged != 2 || stats.Seen != 2 {
		t.Fatalf("rescan after upload: %+v (%v)", stats, err)
	}
	files, err := os.ReadDir(dir)
	if err != nil || len(files) != 2 || files[0].Name() != "Book.epub" || files[1].Name() != "Comic.CBZ" {
		t.Fatalf("files after uploads: %v (%v)", files, err)
	}
	saved, err := os.ReadFile(filepath.Join(dir, "Book.epub"))
	if err != nil || !bytes.Equal(epub, saved) {
		t.Fatal("original upload was changed after a conflict")
	}
	upload(newApp(t, false, nil).setupAdmin(), "book.epub", epub, 404)
}
