import '@fontsource-variable/familjen-grotesk'
import '@fontsource-variable/hanken-grotesk'
import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { App, type Start } from './App'
import { Closing } from './Closing'
import { watchWindow } from './issues'
import { UsersWindow } from './pages/Users'
import { Prompt } from './Prompt'
import './styles.css'

watchWindow()
createRoot(document.getElementById('root')!).render(
  <StrictMode>
    {window.moultPage === 'prompt' ? <Prompt /> : window.moultPage === 'users' ? <UsersWindow /> : <App />}
    <Closing />
  </StrictMode>,
)

declare global {
  interface Window {
    /** Where the backend wants this window to start. */
    moultPage?: Start | 'prompt' | 'users'
  }
}
