import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import App from './App'
import './styles.css'

async function start() {
  // Outside Tauri (plain `npm run dev:web`), use a fake backend for UI work.
  if (import.meta.env.DEV && !('__TAURI_INTERNALS__' in window)) {
    ;(await import('./dev/mock')).install()
  }
  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <App />
    </StrictMode>
  )
}

start()
