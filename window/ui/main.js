const app = document.querySelector('#app')
const line = (text) => {
  const p = document.createElement('p')
  p.textContent = text
  return p
}
try {
  const projects = await window.__TAURI__.core.invoke('projects')
  app.replaceChildren(...projects.map((p) => line(`${p.running ? '●' : '○'} ${p.path}`)))
} catch (e) {
  app.replaceChildren(line(String(e)))
}
