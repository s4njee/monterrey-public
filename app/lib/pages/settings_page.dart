import 'package:material_ui/material_ui.dart';

import '../data/models.dart';
import '../data/session.dart';
import 'change_password_page.dart';
import 'common.dart';

const themeLabels = {
  ThemeMode.system: 'System',
  ThemeMode.light: 'Paper',
  ThemeMode.dark: 'Night',
};

class SettingsPage extends StatefulWidget {
  const SettingsPage({
    super.key,
    required this.session,
    this.showDownloads = true,
  });
  final Session session;
  final bool showDownloads;

  @override
  State<SettingsPage> createState() => _SettingsPageState();
}

class _SettingsPageState extends State<SettingsPage> {
  late Future<List<Book>> _books = widget.session.offlineBooks();
  String? _error;
  bool _busy = false;

  Future<void> _remove(Book book) async {
    try {
      await widget.session.removeDownload(book);
      if (mounted) _refreshDownloads();
    } catch (_) {
      if (mounted) {
        setState(() => _error = 'Could not remove this download. Try again.');
      }
    }
  }

  void _refreshDownloads() {
    final books = widget.session.offlineBooks();
    setState(() {
      _books = books;
    });
  }

  Future<void> _changePassword() async {
    final changed = await Navigator.of(context).push<bool>(
      MaterialPageRoute(
        builder: (_) => ChangePasswordPage(session: widget.session),
      ),
    );
    if (changed == true && mounted) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(
          content: Text(
            'Password changed. Your other devices were signed out.',
          ),
        ),
      );
    }
  }

  Future<void> _signOut() async {
    final remove = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Sign out'),
        content: const Text(
          'Keep your books for the next time you sign in, or remove them to free up storage.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: const Text('Cancel'),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Keep downloads'),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Delete downloads'),
          ),
        ],
      ),
    );
    if (remove == null || !mounted) return;
    setState(() => _busy = true);
    try {
      await widget.session.signOut(removeDownloads: remove);
    } catch (error) {
      if (mounted) {
        setState(
          () => _error = errorMessage(error, 'Could not sign out. Try again.'),
        );
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  String _syncStatus(Session session) {
    final synced = session.lastSyncedAt;
    final text = synced == null
        ? 'Waiting for first sync'
        : (() {
            final date = DateTime.fromMillisecondsSinceEpoch(synced);
            final locale = MaterialLocalizations.of(context);
            return 'Last sync ${locale.formatShortDate(date)} at ${locale.formatTimeOfDay(TimeOfDay.fromDateTime(date))}';
          })();
    final count = session.pendingChanges;
    return '$text · $count pending';
  }

  @override
  Widget build(BuildContext context) {
    final session = widget.session;
    return Scaffold(
      appBar: AppBar(title: const Text('Settings')),
      body: ListenableBuilder(
        listenable: Listenable.merge([session, session.syncUpdates]),
        builder: (context, _) => ListView(
          padding: EdgeInsets.symmetric(
            horizontal: pageGutter(context),
            vertical: 12,
          ),
          children: [
            ListTile(
              contentPadding: EdgeInsets.zero,
              title: Text(session.username ?? ''),
              subtitle: Text(session.server.toString()),
              leading: const Icon(Icons.person_outline),
            ),
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.lock_outline),
              title: const Text('Change password'),
              enabled: !_busy,
              onTap: _changePassword,
            ),
            ListTile(
              contentPadding: EdgeInsets.zero,
              title: const Text('Appearance'),
              trailing: DropdownButton<ThemeMode>(
                value: session.theme,
                onChanged: (theme) {
                  if (theme != null) session.setTheme(theme);
                },
                items: [
                  for (final entry in themeLabels.entries)
                    DropdownMenuItem(
                      value: entry.key,
                      child: Text(entry.value),
                    ),
                ],
              ),
            ),
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.sync),
              title: const Text('Sync'),
              subtitle: Text(_syncStatus(session)),
              trailing: IconButton(
                tooltip: 'Sync now',
                icon: const Icon(Icons.refresh),
                onPressed: () => session.syncNow(),
              ),
            ),
            const Divider(),
            if (widget.showDownloads)
              FutureBuilder(
                future: _books,
                builder: (context, snapshot) {
                  final books = snapshot.data;
                  if (snapshot.hasError) {
                    return InlineError(
                      message: 'Could not load downloads.',
                      onRetry: _refreshDownloads,
                    );
                  }
                  if (books == null) return const LinearProgressIndicator();
                  final bytes = books.fold(0, (sum, book) => sum + book.size);
                  return Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      ListTile(
                        contentPadding: EdgeInsets.zero,
                        title: const Text('Downloads'),
                        subtitle: Text(
                          books.isEmpty
                              ? 'No downloaded books'
                              : '${books.length} books · ${sizeLabel(bytes)}',
                        ),
                      ),
                      for (final book in books)
                        ListTile(
                          contentPadding: EdgeInsets.zero,
                          title: Text(book.title),
                          subtitle: Text(sizeLabel(book.size)),
                          trailing: IconButton(
                            tooltip: 'Remove download',
                            icon: const Icon(Icons.delete_outline),
                            onPressed: () => _remove(book),
                          ),
                        ),
                    ],
                  );
                },
              ),
            const Divider(),
            ListTile(
              contentPadding: EdgeInsets.zero,
              title: const Text('About Monterrey'),
              onTap: () => showAboutDialog(
                context: context,
                applicationName: 'Monterrey',
                applicationVersion: '1.0.0',
                applicationLegalese: 'A self-hosted EPUB and comic reader.',
              ),
            ),
            ListTile(
              contentPadding: EdgeInsets.zero,
              title: const Text('Open-source licences'),
              onTap: () => showLicensePage(
                context: context,
                applicationName: 'Monterrey',
              ),
            ),
            if (_error != null) InlineError(message: _error!),
            ListTile(
              contentPadding: EdgeInsets.zero,
              title: const Text('Sign out'),
              enabled: !_busy,
              onTap: _signOut,
            ),
          ],
        ),
      ),
    );
  }
}
