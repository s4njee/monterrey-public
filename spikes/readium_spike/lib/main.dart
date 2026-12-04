// Spike S0.3.1 / S0.3.3 (Android half): Readium in Flutter via flutter_readium.
//
// Opens Middlemarch (bundled asset) in ReadiumReaderWidget with Paper reading
// preferences and Literata, with a Flutter overlay (title bar + footer) on top
// of the native navigator.
//
// Run with --dart-define=SPIKE_AUTO=true to execute the locator checks and print
// `SPIKE_ROW {json}` lines:
//   1. jump to 5 points of the book and record Readium's Locator (android-own)
//   2. replay the web reader's Locators (assets/locators-web.json) and record
//      where Android lands (web->android drift)
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter_readium/flutter_readium.dart';

const _auto = bool.fromEnvironment('SPIKE_AUTO');

// Paper tokens (design/tokens.json) — duplicated here because the spike is standalone.
const _bg = Color(0xFFF5EEE1);
const _ink = Color(0xFF3B2A1E);
const _faint = Color(0xFFA8957F);
const _line = Color(0xFFE6DAC6);
const _progress = Color(0xFFC98A5C);

void main() => runApp(const MaterialApp(debugShowCheckedModeBanner: false, home: SpikeReader()));

class SpikeReader extends StatefulWidget {
  const SpikeReader({super.key});

  @override
  State<SpikeReader> createState() => _SpikeReaderState();
}

class _SpikeReaderState extends State<SpikeReader> {
  final _readium = FlutterReadium();
  final _subs = <StreamSubscription<Object?>>[];
  Publication? _pub;
  Locator? _locator;
  String? _error;
  bool _chrome = true;
  bool _ran = false;
  final _openWatch = Stopwatch();

  static final _fonts = [
    ReaderFontFamily(
      name: 'Literata',
      faces: const [
        ReaderFontFace(asset: 'assets/fonts/Literata.ttf'),
        ReaderFontFace(asset: 'assets/fonts/Literata-Italic.ttf', style: ReaderFontStyle.italic),
      ],
    ),
  ];

  static const _prefs = EPUBPreferences(
    backgroundColor: _bg,
    textColor: _ink,
    fontFamily: 'Literata',
    lineHeight: 1.65,
    textAlign: TextAlign.justify,
    hyphens: true,
    publisherStyles: false,
  );

  @override
  void initState() {
    super.initState();
    _subs.add(_readium.onTextLocatorChanged.listen((l) => setState(() => _locator = l)));
    _subs.add(_readium.onErrorEvent.listen((e) => debugPrint('SPIKE_ERROR $e')));
    _subs.add(_readium.onReaderStatusChanged.listen((s) async {
      debugPrint('SPIKE_STATUS $s after ${_openWatch.elapsedMilliseconds} ms');
      if (s == ReadiumReaderStatus.ready) {
        await _readium.setEPUBPreferences(_prefs);
        if (_auto && !_ran) {
          _ran = true;
          unawaited(_runChecks());
        }
      }
    }));
    _open();
  }

  Future<void> _open() async {
    try {
      _openWatch.start();
      final data = await rootBundle.load('assets/books/middlemarch.epub');
      final file = File('${Directory.systemTemp.path}/middlemarch.epub');
      await file.writeAsBytes(data.buffer.asUint8List(), flush: true);
      final pub = await _readium.openPublication(Uri.file(file.path).toString());
      debugPrint('SPIKE_OPENED "${pub.metadata.title}" in ${_openWatch.elapsedMilliseconds} ms, '
          '${pub.readingOrder.length} spine items');
      if (mounted) setState(() => _pub = pub);
    } catch (e) {
      debugPrint('SPIKE_ERROR open: $e');
      if (mounted) setState(() => _error = '$e');
    }
  }

  /// Waits for the locator to settle after a navigation.
  Future<Locator?> _settle() async {
    await Future<void>.delayed(const Duration(milliseconds: 1500));
    return _locator;
  }

  void _row(Map<String, Object?> row) => debugPrint('SPIKE_ROW ${jsonEncode(row)}');

  Future<void> _runChecks() async {
    await _settle();
    // 1. Android's own Locators at the same fractions the web run used.
    for (final frac in const [0.02, 0.2, 0.45, 0.7, 0.95]) {
      await _readium.goToProgression(frac);
      final l = await _settle();
      _row({'kind': 'android-own', 'target': frac, 'locator': l?.toJson()});
    }

    // 2. Replay the web reader's Locators.
    final web = jsonDecode(await rootBundle.loadString('assets/locators-web.json')) as Map<String, dynamic>;
    for (final p in (web['positions'] as List).cast<Map<String, dynamic>>()) {
      final saved = Locator.fromJson(p['saved'] as Map<String, dynamic>);
      if (saved == null) continue;
      final ok = await _readium.goToLocator(saved);
      final l = await _settle();
      final a = saved.locations, b = l?.locations;
      _row({
        'kind': 'web->android',
        'target': p['target'],
        'ok': ok,
        'sameHref': l != null && _sameHref(saved.href, l.href),
        'webPosition': a?.position,
        'androidPosition': b?.position,
        'webProgression': a?.progression,
        'androidProgression': b?.progression,
        'webTotal': a?.totalProgression,
        'androidTotal': b?.totalProgression,
        'restored': l?.toJson(),
      });
    }

    // 3. TOC jump (goByLink) to "XXXVII".
    final toc = _pub!.tocFlattened;
    final entry = toc.firstWhere((l) => l.href.contains('chapter-37'), orElse: () => toc.first);
    final tocOk = await _readium.goByLink(entry, _pub!);
    final atToc = await _settle();
    _row({'kind': 'toc', 'ok': tocOk, 'tocEntries': toc.length, 'target': entry.href, 'landed': atToc?.href});

    // 4. Scroll mode via preferences, then back to paged.
    await _readium.setEPUBPreferences(_prefs.copyWith(scroll: true));
    final inScroll = await _settle();
    debugPrint('SPIKE_SCREENSHOT scroll');
    await Future<void>.delayed(const Duration(seconds: 3));
    await _readium.setEPUBPreferences(_prefs.copyWith(scroll: false));
    _row({'kind': 'scroll', 'hrefKept': inScroll?.href == atToc?.href});

    // 5. Text selection: the host long-presses (adb) after this line.
    debugPrint('SPIKE_SELECT_NOW');
    await Future<void>.delayed(const Duration(seconds: 20));
    debugPrint('SPIKE_DONE');
  }

  static bool _sameHref(String a, String b) {
    String norm(String h) => Uri.decodeFull(h.split('#').first.replaceFirst(RegExp(r'^/+'), ''));
    return norm(a) == norm(b);
  }

  @override
  void dispose() {
    for (final s in _subs) {
      s.cancel();
    }
    if (_pub != null) unawaited(_readium.closePublication());
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final loc = _locator?.locations;
    final total = loc?.totalProgression ?? 0;
    return Scaffold(
      backgroundColor: _bg,
      body: SafeArea(
        child: Column(
          children: [
            AnimatedOpacity(
              opacity: _chrome ? 1 : 0,
              duration: const Duration(milliseconds: 200),
              child: Padding(
                padding: const EdgeInsets.fromLTRB(24, 12, 24, 0),
                child: Row(
                  children: [
                    const Text('‹', style: TextStyle(color: _faint, fontSize: 22)),
                    Expanded(
                      child: Text(
                        _pub?.metadata.title ?? '',
                        textAlign: TextAlign.center,
                        style: const TextStyle(
                            fontFamily: 'Literata', fontStyle: FontStyle.italic, fontSize: 14, color: _faint),
                      ),
                    ),
                    GestureDetector(
                      onTap: () => setState(() => _chrome = !_chrome),
                      child: const Text('Aa', style: TextStyle(fontFamily: 'Literata', fontSize: 16, color: _faint)),
                    ),
                  ],
                ),
              ),
            ),
            Expanded(
              child: _error != null
                  ? Center(child: Text(_error!))
                  : _pub == null
                      ? const Center(child: CircularProgressIndicator())
                      : ReadiumReaderWidget(
                          publication: _pub!,
                          fontFamilyDeclarations: _fonts,
                          onTextSelected: (e) => _row({'kind': 'selection', 'event': '$e'}),
                          // The design's selection menu: Highlight / Note (+ system Copy).
                          selectionActions: const [
                            SelectionAction(id: 'highlight', title: 'Highlight'),
                            SelectionAction(id: 'note', title: 'Note'),
                          ],
                          onSelectionAction: (e) =>
                              _row({'kind': 'selection-action', 'action': e.actionId, 'locator': e.locator.toJson()}),
                        ),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(32, 8, 32, 16),
              child: Column(
                children: [
                  ClipRRect(
                    borderRadius: BorderRadius.circular(2),
                    child: LinearProgressIndicator(
                        value: total, minHeight: 3, color: _progress, backgroundColor: _line),
                  ),
                  const SizedBox(height: 8),
                  Row(
                    mainAxisAlignment: MainAxisAlignment.spaceBetween,
                    children: [
                      Text(loc?.position != null ? 'Page ${loc!.position}' : '',
                          style: const TextStyle(fontSize: 12, color: _faint)),
                      Text('${(total * 100).toStringAsFixed(1)}%', style: const TextStyle(fontSize: 12, color: _faint)),
                    ],
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
