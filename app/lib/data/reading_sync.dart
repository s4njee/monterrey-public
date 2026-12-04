import 'models.dart';

class ReadingResume {
  const ReadingResume(this.initial, {this.offer});
  final Json initial;
  final Json? offer;
}

ReadingResume chooseReadingResume(Json local, Json remote, int pageCount) {
  final here = local['locator'] as Json?;
  final there = remote['locator'] as Json?;
  if (there == null) return ReadingResume(local);
  if (here == null) return ReadingResume(remote);
  if ((remote['progressUpdatedAt'] as int? ?? 0) <=
      (local['progressUpdatedAt'] as int? ?? 0)) {
    return ReadingResume(local);
  }
  final a = locatorPosition(here);
  final b = locatorPosition(there);
  if (a != null && b != null && a > 0 && b > 0) {
    return (a - b).abs() <= 1
        ? ReadingResume(remote)
        : ReadingResume(local, offer: remote);
  }
  final first = local['totalProgression'] as num?;
  final second = remote['totalProgression'] as num?;
  final nearby =
      first != null &&
      second != null &&
      pageCount > 0 &&
      (first - second).abs() * pageCount <= 1;
  return nearby ? ReadingResume(remote) : ReadingResume(local, offer: remote);
}

String locatorHref(Json locator) {
  final href = (locator['href'] as String? ?? '').split('#').first;
  try {
    return Uri.decodeFull(href).replaceFirst(RegExp(r'^/+'), '');
  } on FormatException {
    return href;
  }
}

bool sameReadingPage(Json? a, Json b) =>
    a != null &&
    locatorHref(a) == locatorHref(b) &&
    locatorPosition(a) == locatorPosition(b) &&
    (locatorPosition(a) != null ||
        (a['locations'] as Json?)?['progression'] ==
            (b['locations'] as Json?)?['progression']);
