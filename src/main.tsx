import '@fontsource-variable/familjen-grotesk'
import '@fontsource-variable/hanken-grotesk'
import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { App } from './App'
import { Prompt } from './Prompt'
import './styles.css'

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    {window.moultPage === 'prompt' ? <Prompt /> : <App />}
  </StrictMode>,
)

declare global {
  interface Window {
    /** Where the backend wants this window to start. */
    moultPage?: 'tidy' | 'prompt'
  }
}
