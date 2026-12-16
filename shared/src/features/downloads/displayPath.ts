/**
 * A path as the person should read it. Windows gives canonical paths in the extended-length form
 * (`\\?\C:\Users\…`, `\\?\UNC\server\share\…`); the prefix is dropped for display only. File
 * operations keep the real path.
 */
export function displayPath(path: string): string {
  if (path.startsWith("\\\\?\\UNC\\")) return "\\\\" + path.slice(8);
  if (path.startsWith("\\\\?\\")) return path.slice(4);
  return path;
}
