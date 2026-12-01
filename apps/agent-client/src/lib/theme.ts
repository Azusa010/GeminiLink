export function syncDocumentTheme(prefersDark: boolean, root: HTMLElement = document.documentElement) {
  root.classList.toggle("dark", prefersDark)
}

export function watchDocumentTheme(win: Window = window) {
  const media = win.matchMedia("(prefers-color-scheme: dark)")
  const apply = () => syncDocumentTheme(media.matches, win.document.documentElement)
  apply()
  media.addEventListener("change", apply)
  return () => media.removeEventListener("change", apply)
}
