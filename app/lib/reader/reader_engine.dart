import 'package:material_ui/material_ui.dart';

import '../data/models.dart';
import '../data/reading_settings.dart';
import '../theme/paper_theme.dart';

abstract interface class ReaderEngine {
  int get pageCount;
  Widget view();
  Future<void> seek(int page);
  Future<void> goTo(Json locator);
  Future<void> jump(Chapter chapter);

  /// Applies the reading settings; [textScale] is the system text scale, which
  /// sets the text size until the reader picks one.
  Future<void> preferences(
    PaperColors colors,
    ReadingSettings settings,
    double textScale,
  );
  Future<void> close();
}
