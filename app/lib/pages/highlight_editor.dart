import 'dart:math';

import 'package:material_ui/material_ui.dart';
import 'package:share_plus/share_plus.dart';

import '../data/models.dart';
import '../data/notes_export.dart';
import '../data/session.dart';
import '../data/sync_journal.dart';
import '../theme/paper_theme.dart';
import '../ui/highlight_style.dart';
import 'common.dart';

String highlightQuote(Json locator) =>
    (locator['text'] as Json?)?['highlight'] as String? ?? '';

String newHighlightId() {
  final random = Random.secure();
  return List.generate(
    16,
    (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
  ).join();
}

Future<Json?> editHighlight(
  BuildContext context, {
  required Json locator,
  SyncRecord? record,
}) => showDialog<Json>(
  context: context,
  builder: (_) => _HighlightEditor(locator: locator, record: record),
);

class _HighlightEditor extends StatefulWidget {
  const _HighlightEditor({required this.locator, this.record});
  final Json locator;
  final SyncRecord? record;

  @override
  State<_HighlightEditor> createState() => _HighlightEditorState();
}

class _HighlightEditorState extends State<_HighlightEditor> {
  late final _note = TextEditingController(
    text: widget.record?.value['note'] as String?,
  );
  late String _color = widget.record?.value['color'] as String? ?? 'paper';

  @override
  void dispose() {
    _note.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(widget.record == null ? 'Add note' : 'Edit highlight'),
    content: SingleChildScrollView(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          Text(
            highlightQuote(widget.locator),
            maxLines: 5,
            overflow: TextOverflow.ellipsis,
            style: Theme.of(context).textTheme.bodyLarge,
          ),
          const SizedBox(height: 12),
          TextField(
            controller: _note,
            decoration: const InputDecoration(labelText: 'Note'),
            minLines: 2,
            maxLines: 5,
            maxLength: 3500,
          ),
          const SizedBox(height: 8),
          Wrap(
            spacing: 6,
            children: [
              for (final entry in highlightColors.entries)
                ChoiceChip(
                  label: Text(entry.value),
                  selected: _color == entry.key,
                  selectedColor: highlightTint(context.colors, entry.key),
                  onSelected: (_) => setState(() => _color = entry.key),
                ),
            ],
          ),
        ],
      ),
    ),
    actions: [
      if (widget.record != null)
        TextButton(
          onPressed: () =>
              Navigator.pop(context, <String, dynamic>{'deleted': true}),
          child: const Text('Delete'),
        ),
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: const Text('Cancel'),
      ),
      FilledButton(
        onPressed: () => Navigator.pop(context, <String, dynamic>{
          'locator': widget.locator,
          'color': _color,
          'note': _note.text.trim(),
        }),
        child: const Text('Save'),
      ),
    ],
  );
}

class BookNotes extends StatefulWidget {
  const BookNotes({
    super.key,
    required this.session,
    required this.book,
    this.onOpen,
  });
  final Session session;
  final Book book;

  /// Opens the reader at a note's passage.
  final ValueChanged<Json>? onOpen;

  @override
  State<BookNotes> createState() => _BookNotesState();
}

/// Notes and highlights for a book (plan S5.3.1): grouped by chapter, filtered
/// by colour or text, opened in the reader, and exported as Markdown.
class _BookNotesState extends State<BookNotes> {
  String? _error;
  String _query = '';
  String? _color;

  Future<void> _edit(SyncRecord record) async {
    final value = await editHighlight(
      context,
      locator: record.value['locator'] as Json,
      record: record,
    );
    if (!mounted || value == null) return;
    try {
      await widget.session.saveHighlight(
        widget.book,
        record.id,
        value,
        after: record.updatedAt,
      );
    } catch (_) {
      if (mounted) setState(() => _error = 'Could not save this highlight.');
    }
  }

  Future<void> _export() async {
    final markdown = notesMarkdown(
      widget.book,
      widget.session.highlights(widget.book.id),
    );
    await SharePlus.instance.share(
      ShareParams(text: markdown, subject: '${widget.book.title} · Notes'),
    );
  }

  @override
  Widget build(BuildContext context) {
    final c = context.colors;
    return SafeArea(
      child: SizedBox(
        height: MediaQuery.sizeOf(context).height * 0.75,
        child: ListenableBuilder(
          listenable: widget.session.syncUpdates,
          builder: (context, _) {
            final all = widget.session.highlights(widget.book.id);
            final used = {
              for (final r in all)
                if (r.value['deleted'] != true)
                  r.value['color'] as String? ?? 'paper',
            };
            final groups = groupNotes(
              widget.book,
              all,
              query: _query,
              color: _color,
            );
            return ListView(
              padding: EdgeInsets.fromLTRB(
                24,
                0,
                24,
                MediaQuery.viewInsetsOf(context).bottom + 24,
              ),
              children: [
                Row(
                  children: [
                    Expanded(
                      child: Text(
                        'Notes',
                        style: PaperText.sheetTitle.copyWith(color: c.ink),
                      ),
                    ),
                    if (all.isNotEmpty)
                      IconButton(
                        tooltip: 'Export as Markdown',
                        icon: const Icon(Icons.ios_share),
                        onPressed: _export,
                      ),
                  ],
                ),
                if (_error != null) InlineError(message: _error!),
                if (all.isNotEmpty) ...[
                  const SizedBox(height: PaperSpace.s8),
                  TextField(
                    decoration: const InputDecoration(
                      hintText: 'Search notes',
                      prefixIcon: Icon(Icons.search),
                    ),
                    onChanged: (v) => setState(() => _query = v),
                  ),
                  if (used.length > 1) ...[
                    const SizedBox(height: PaperSpace.s10),
                    Wrap(
                      spacing: PaperSpace.s8,
                      children: [
                        ChoiceChip(
                          label: const Text('All'),
                          selected: _color == null,
                          onSelected: (_) => setState(() => _color = null),
                        ),
                        for (final entry in highlightColors.entries)
                          if (used.contains(entry.key))
                            ChoiceChip(
                              avatar: CircleAvatar(
                                backgroundColor: highlightTint(c, entry.key),
                              ),
                              label: Text(entry.value),
                              selected: _color == entry.key,
                              onSelected: (on) => setState(
                                () => _color = on ? entry.key : null,
                              ),
                            ),
                      ],
                    ),
                  ],
                ],
                if (groups.isEmpty)
                  Padding(
                    padding: const EdgeInsets.only(top: 16),
                    child: Text(
                      all.isEmpty
                          ? 'No notes or highlights for this book.'
                          : 'No notes match.',
                      style: PaperText.body.copyWith(color: c.textSecondary),
                    ),
                  ),
                for (final (chapter, notes) in groups) ...[
                  Padding(
                    padding: const EdgeInsets.only(
                      top: PaperSpace.s22,
                      bottom: PaperSpace.s6,
                    ),
                    child: Text(
                      (chapter.isEmpty ? 'Notes' : chapter).toUpperCase(),
                      style: PaperText.eyebrow.copyWith(color: c.textTertiary),
                    ),
                  ),
                  for (final n in notes) _note(context, n),
                ],
              ],
            );
          },
        ),
      ),
    );
  }

  Widget _note(BuildContext context, NoteEntry n) {
    final c = context.colors;
    final date = MaterialLocalizations.of(context).formatMediumDate(n.updated);
    return InkWell(
      onTap: widget.onOpen == null
          ? () => _edit(n.record)
          : () => widget.onOpen!(n.locator),
      child: Container(
        padding: const EdgeInsets.symmetric(vertical: PaperSpace.s12),
        decoration: BoxDecoration(
          border: Border(bottom: BorderSide(color: c.line)),
        ),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Container(
              width: 4,
              height: 44,
              margin: const EdgeInsets.only(right: PaperSpace.s12, top: 4),
              decoration: BoxDecoration(
                color: highlightTint(c, n.color),
                borderRadius: BorderRadius.circular(2),
              ),
            ),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    n.quote.isEmpty ? 'Highlighted passage' : '“${n.quote}”',
                    maxLines: 4,
                    overflow: TextOverflow.ellipsis,
                    style: PaperText.description.copyWith(
                      color: c.ink,
                      fontStyle: FontStyle.italic,
                    ),
                  ),
                  if (n.note.isNotEmpty) ...[
                    const SizedBox(height: PaperSpace.s6),
                    Text(
                      n.note,
                      style: PaperText.body.copyWith(color: c.textBody),
                    ),
                  ],
                  const SizedBox(height: PaperSpace.s6),
                  Text(
                    'Page ${n.position} · $date',
                    style: PaperText.small.copyWith(color: c.textTertiary),
                  ),
                ],
              ),
            ),
            IconButton(
              tooltip: 'Edit',
              icon: const Icon(Icons.edit_outlined, size: 20),
              onPressed: () => _edit(n.record),
            ),
          ],
        ),
      ),
    );
  }
}
