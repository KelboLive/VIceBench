import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import './globals.css'
import App from './App'

function render() {
  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <App />
    </StrictMode>,
  )
}

// DEMO MODE — `?demo=1` installs a fake Tauri backend (see demo.ts) before
// the app renders, so the whole UI runs with no game and no Rust process.
if (new URLSearchParams(window.location.search).get('demo') === '1') {
  void import('./demo').then(({ installDemo }) => {
    installDemo()
    render()
  })
} else {
  render()
}
