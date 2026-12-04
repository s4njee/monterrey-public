import 'package:material_ui/material_ui.dart';

import '../theme/paper_theme.dart';

const highlightColors = {
  'paper': 'Paper',
  'rose': 'Rose',
  'sage': 'Sage',
  'lavender': 'Lavender',
};

Color highlightTint(PaperColors colors, String name) => switch (name) {
  'rose' =>
    colors.bg.computeLuminance() < 0.2
        ? const Color(0xFF69423D)
        : const Color(0xFFF2CBC0),
  'sage' =>
    colors.bg.computeLuminance() < 0.2
        ? const Color(0xFF405139)
        : const Color(0xFFD5E1B9),
  'lavender' =>
    colors.bg.computeLuminance() < 0.2
        ? const Color(0xFF594865)
        : const Color(0xFFE3D4EE),
  _ => Color.alphaBlend(colors.highlight, colors.bg),
};
