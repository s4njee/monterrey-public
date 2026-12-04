package httpapi

import (
	"encoding/json"
	"net/http"
	"strconv"
	"testing"
	"time"

	"monterrey/server/internal/store"
)

func TestSyncAcrossSessions(t *testing.T) {
	app := newApp(t, true, nil)
	web := app.setupAdmin()
	mobile := app.device("ada", pw)
	var list struct{ Items []summary }
	mobile.json("GET", "/api/books?q=middlemarch", nil, 200, &list)
	if len(list.Items) != 1 {
		t.Fatal("middlemarch fixture missing")
	}
	path := "/api/books/" + list.Items[0].ID
	base := time.Now().Add(-time.Minute).UnixMilli()
	early := json.RawMessage(`{"href":"epub/text/chapter-2.xhtml","type":"application/xhtml+xml","locations":{"position":15,"totalProgression":0.02}}`)
	late := json.RawMessage(`{"href":"epub/text/chapter-40.xhtml","type":"application/xhtml+xml","locations":{"position":341,"totalProgression":0.4}}`)
	position := func(locator json.RawMessage, progression float64, time int64) map[string]any {
		return map[string]any{"locator": locator, "updatedAt": time, "totalProgression": progression}
	}
	type feed struct {
		Changes    []store.SyncItem
		NextCursor int64
		HasMore    bool
	}
	var state store.Progress
	mobile.json("PUT", path+"/progress", position(early, 0.02, base), 200, nil)
	web.json("GET", path+"/progress", nil, 200, &state)
	if state.ProgressUpdated != base || state.ReceivedAt < base || state.DeviceName != "Pixel Tablet" || state.DeviceID <= 0 {
		t.Fatalf("progress attribution: %+v", state)
	}
	web.json("PUT", path+"/progress", position(late, 0.4, base+20), 200, nil)
	web.json("PUT", path+"/state", map[string]any{"status": "finished", "updatedAt": base + 30}, 200, nil)
	mobile.json("PUT", path+"/state", map[string]any{"status": "reading", "opened": true, "updatedAt": base + 10}, 200, nil)
	mobile.json("PUT", path+"/progress", position(early, 0.02, base+20), 200, &state)
	if string(state.Locator) != string(late) || state.TotalProgression != 0.4 {
		t.Fatalf("a tie changed the winning position: %+v", state)
	}
	bad := position(early, 0.02, base+40)
	bad["deviceId"] = state.DeviceID
	mobile.json("PUT", path+"/progress", bad, 400, nil)
	mobile.json("PUT", path+"/progress", position(early, 1.2, base), 400, nil)

	var initial feed
	mobile.json("GET", "/api/sync", nil, 200, &initial)
	if len(initial.Changes) != 1 || initial.HasMore || initial.NextCursor == 0 {
		t.Fatalf("initial feed = %+v", initial)
	}
	var book store.SyncBook
	if err := json.Unmarshal(initial.Changes[0].Value, &book); err != nil {
		t.Fatal(err)
	}
	if book.Status != "finished" || book.OpenedUpdated != base+10 || book.LastOpenedAt == nil ||
		*book.LastOpenedAt != (base+10)/1000 || book.ProgressUpdated != base+20 {
		t.Fatalf("independent field clocks = %+v", book)
	}

	annotation := path + "/highlights/portable-quote"
	anchor := json.RawMessage(`{"href":"epub/text/chapter-2.xhtml","type":"application/xhtml+xml","locations":{"cssSelector":"p:nth-of-type(1)"},"text":{"before":"The ","highlight":"selected passage","after":" continues."}}`)
	mobile.json("PUT", annotation, map[string]any{"locator": anchor, "note": "Tablet note", "updatedAt": base + 40}, 200, nil)
	var annotations []store.SyncItem
	web.json("GET", path+"/highlights", nil, 200, &annotations)
	if len(annotations) != 1 || annotations[0].UpdatedAt != base+40 {
		t.Fatalf("web highlights = %+v", annotations)
	}
	web.json("PUT", annotation, map[string]any{"locator": anchor, "note": "Browser note", "color": "sage", "updatedAt": base + 50}, 200, nil)
	var updates feed
	cursor := "/api/sync?since=" + strconv.FormatInt(initial.NextCursor, 10)
	mobile.json("GET", cursor, nil, 200, &updates)
	if len(updates.Changes) != 1 || updates.Changes[0].Kind != "highlight" {
		t.Fatalf("delta = %+v", updates)
	}
	var value struct {
		Note    string
		Color   string
		Locator json.RawMessage
	}
	if err := json.Unmarshal(updates.Changes[0].Value, &value); err != nil {
		t.Fatal(err)
	}
	if value.Note != "Browser note" || value.Color != "sage" || string(value.Locator) != string(anchor) {
		t.Fatalf("highlight = %+v", value)
	}

	web.json("PUT", annotation, map[string]any{"deleted": true, "updatedAt": base + 60}, 200, nil)
	var deletion store.SyncItem
	mobile.json("PUT", annotation, map[string]any{"locator": anchor, "updatedAt": base + 59}, 200, &deletion)
	if deletion.UpdatedAt != base+60 || string(deletion.Value) != `{"deleted":true}` {
		t.Fatalf("stale edit resurrected a highlight: %+v", deletion)
	}
	mobile.json("PUT", path+"/collection", map[string]any{"name": "Book club", "updatedAt": base + 70}, 200, nil)
	web.json("GET", "/api/sync?since="+strconv.FormatInt(updates.NextCursor, 10), nil, 200, &updates)
	if len(updates.Changes) != 2 || updates.Changes[1].ID != "Book club" {
		t.Fatalf("deletion and membership delta = %+v", updates)
	}
	cursor = "/api/sync?since=" + strconv.FormatInt(updates.NextCursor, 10)
	web.json("GET", cursor, nil, 200, &updates)
	if len(updates.Changes) != 0 {
		t.Fatalf("cursor repeated changes: %+v", updates)
	}

	web.json("POST", "/api/admin/users", map[string]any{"username": "other", "password": pw}, 201, nil)
	other := app.device("other", pw)
	other.json("GET", "/api/sync", nil, 200, &updates)
	if len(updates.Changes) != 0 {
		t.Fatal("sync exposed another reader's records")
	}
	var collections []store.CollectionSummary
	web.json("GET", "/api/collections", nil, 200, &collections)
	if len(collections) != 1 || collections[0] != (store.CollectionSummary{Name: "Book club", Books: 1}) {
		t.Fatalf("web collections = %+v", collections)
	}
	const shelf = "/api/books?collection=Book+club"
	web.json("GET", shelf, nil, 200, &list)
	if len(list.Items) != 1 || "/api/books/"+list.Items[0].ID != path {
		t.Fatalf("collection shelf = %+v", list.Items)
	}
	other.json("GET", "/api/collections", nil, 200, &collections)
	other.json("GET", shelf, nil, 200, &list)
	if len(collections) != 0 || len(list.Items) != 0 {
		t.Fatal("collection shelves exposed another reader's memberships")
	}
	mobile.json("PUT", path+"/collection", map[string]any{"name": "Book club", "deleted": true, "updatedAt": base + 75}, 200, nil)
	web.json("GET", "/api/collections", nil, 200, &collections)
	web.json("GET", shelf, nil, 200, &list)
	if len(collections) != 0 || len(list.Items) != 0 {
		t.Fatal("a deleted membership stayed on the shelf")
	}
	(&client{app: app}).json("GET", "/api/sync", nil, http.StatusUnauthorized, nil)
	web.csrf = false
	web.json("PUT", annotation, map[string]any{"deleted": true, "updatedAt": base + 80}, 403, nil)
}
