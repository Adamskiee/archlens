import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import 'allo-font';
import '@fontsource-variable/jetbrains-mono';
import { App } from './App';
import './index.css';

const rootElement = document.getElementById('root');
if (!rootElement) {
  throw new Error('Root element #root was not found.');
}

createRoot(rootElement).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
