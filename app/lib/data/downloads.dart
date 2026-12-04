import 'dart:async';

import 'package:background_downloader/background_downloader.dart';
import 'package:flutter/foundation.dart';

import 'api.dart';
import 'local_library.dart';
import 'models.dart';

class Downloads extends ChangeNotifier {
  Downloads(this.local);

  final LocalLibrary local;
  final completed = ValueNotifier(0);
  final FileDownloader _downloader = FileDownloader();
  final _active = <String, Completer<void>>{};
  final _progress = <String, double>{};
  final _deletions = <String, Future<void>>{};
  final _starting = <String, Future<void>>{};
  late final Future<void> _ready = _initialize();

  StreamSubscription<TaskUpdate>? _updates;

  Future<void> _initialize() async {
    _updates = _downloader.updates.listen(_onUpdate);
    await _downloader.resumeFromBackground();
  }

  String _id(String account, Book book) => '$account-${storageKey(book.id)}';
  double? progress(String account, Book book) => _progress[_id(account, book)];

  bool has(String account, Book book) {
    final file = local.download(account, book);
    return file.existsSync() &&
        (book.size <= 0 || file.lengthSync() == book.size);
  }

  Future<void> get(
    String account,
    Book book,
    MonterreyApi api, {
    required bool Function() sessionIsCurrent,
  }) async {
    await _ready;
    final id = _id(account, book);
    await _deletions[id];
    if (!sessionIsCurrent()) {
      throw const AppError('Sign in again to download this book.');
    }
    if (has(account, book)) return;
    final existing = _active[id];
    if (existing != null) return existing.future;

    final completion = Completer<void>();
    _active[id] = completion;
    _progress[id] = -1;
    notifyListeners();
    final start = _schedule(account, book, api, id).catchError((Object error) {
      _finish(id, error);
    });
    _starting[id] = start;
    unawaited(
      start.whenComplete(() {
        _starting.remove(id);
      }),
    );
    return completion.future;
  }

  Future<void> _schedule(
    String account,
    Book book,
    MonterreyApi api,
    String id,
  ) async {
    final file = local.download(account, book);
    final task = DownloadTask(
      taskId: id,
      // Comics come as CBZ, which the reader opens (a CBR is repacked).
      url: api
          .endpoint(
            '${api.bookPath(book.id)}/file${book.comic ? '?as=cbz' : ''}',
          )
          .toString(),
      headers: api.headers,
      baseDirectory: BaseDirectory.applicationSupport,
      directory: local.downloadDirectory(account),
      filename: local.filename(book),
      displayName: book.title,
      updates: Updates.statusAndProgress,
      allowPause: true,
      retries: 2,
    );
    // A worker can outlive the Dart process. Attach to it when the app relaunches.
    final running = await _downloader.allTasks(
      includeTasksWaitingToRetry: true,
    );
    if (running.any((task) => task.taskId == id) || has(account, book)) {
      if (has(account, book)) _finish(id);
      return;
    }
    if (await file.exists()) await file.delete();
    if (!await _downloader.resume(task) && !await _downloader.enqueue(task)) {
      throw const AppError('The download could not start. Try again.');
    }
  }

  void _onUpdate(TaskUpdate update) {
    final id = update.task.taskId;
    if (update is TaskProgressUpdate && _active.containsKey(id)) {
      if (update.progress >= 0 && update.progress <= 1) {
        _progress[id] = update.progress;
        notifyListeners();
      }
    }
    if (update is! TaskStatusUpdate) return;
    switch (update.status) {
      case TaskStatus.complete:
        completed.value++;
        _finish(id);
      case TaskStatus.failed:
      case TaskStatus.notFound:
      case TaskStatus.canceled:
      case TaskStatus.paused:
        final error = update.exception;
        final status =
            update.responseStatusCode ??
            (error is TaskHttpException ? error.httpResponseCode : null);
        _finish(
          id,
          AppError(
            status == 401 ? 'Your session expired. Sign in again.' : 'The download stopped. Check your connection or available storage and try again.',
            status: status,
          ),
        );
      default:
        break;
    }
  }

  void _finish(String id, [Object? error]) {
    final completion = _active.remove(id);
    _progress.remove(id);
    if (completion != null) {
      if (error == null) {
        completion.complete();
      } else {
        completion.completeError(error);
      }
    }
    notifyListeners();
  }

  Future<void> remove(String account, Book book) {
    final id = _id(account, book);
    return _deletions.putIfAbsent(
      id,
      () => _remove(account, book, id).whenComplete(() {
        _deletions.remove(id);
      }),
    );
  }

  Future<void> _remove(String account, Book book, String id) async {
    await _ready;
    await _starting[id];
    await _downloader.cancelTaskWithId(id);
    _finish(id, const AppError('The download was removed.'));
    final file = local.download(account, book);
    if (await file.exists()) await file.delete();
    await local.forgetDownload(account, book);
    completed.value++;
    notifyListeners();
  }

  @override
  void dispose() {
    unawaited(_updates?.cancel());
    completed.dispose();
    super.dispose();
  }

  Future<void> cancelAccount(String account) async {
    await _ready;
    await Future.wait([
      for (final entry in _starting.entries)
        if (entry.key.startsWith('$account-')) entry.value,
    ]);
    final tasks = await _downloader.allTasks();
    final ids = [
      for (final task in tasks)
        if (task.taskId.startsWith('$account-')) task.taskId,
    ];
    if (ids.isNotEmpty) await _downloader.cancelTasksWithIds(ids);
  }
}
