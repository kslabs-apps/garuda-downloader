// Whether saving Settings must redraw the window in another language. The form's own copy of
// the settings already holds the new choice, so the comparison is with the language the
// window was showing when the dialog opened (`shown`), never with the form's value.
export function languageChanged(shown: string, saved: string): boolean {
  return shown !== saved;
}
