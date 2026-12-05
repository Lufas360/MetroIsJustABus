import InboxPage from './pages/InboxPage'
import { lazy, Suspense } from 'react'
import { Link, NavLink, Route, Routes, useLocation } from 'react-router-dom'
import NetworkPage from './pages/NetworkPage'
import JourneyPage from './pages/JourneyPage'
import AccountPage from './pages/AccountPage'
import Placeholder from './pages/Placeholder'
import AuthProvider from './auth/AuthProvider'
import LoginPage from './pages/LoginPage'
import RegisterPage from './pages/RegisterPage'
import DevelopmentPage from './pages/DevelopmentPage'

const MapPage = lazy(() => import('./pages/MapPage'))

export default function App() {
  return <AuthProvider><AppContent /></AuthProvider>
}

function AppContent() {
  const { pathname } = useLocation()
  return (
    <div className="app">
      <a className="skip-link" href="#conteudo">Saltar para o conteúdo</a>
      <header className="topbar">
        <Link className="brand" to="/"><span className="brand-mark" aria-hidden="true"><i /><i /></span>MetroIsJustABus</Link>
        <nav aria-label="Navegação principal">
          <Link to="/" aria-current={pathname === '/' || /^\/journeys\/?$/i.test(pathname) ? 'page' : undefined}>Início</Link>
          <NavLink to="/map">Mapa</NavLink>
          <NavLink to="/network">Horários</NavLink>
          <NavLink to="/tickets">Bilhetes</NavLink>
          <NavLink to="/account">Conta</NavLink>
        </nav>
      </header>
      <main id="conteudo" tabIndex={-1}>
        <Routes>
          <Route path="/" element={<JourneyPage />} />
          <Route path="/map" element={<Suspense fallback={<p className="content-page" role="status">A carregar o mapa…</p>}><MapPage /></Suspense>} />
          <Route path="/notifications" element={<InboxPage />} />
          <Route path="/account" element={<AccountPage />} />
          <Route path="/login" element={<LoginPage />} />
          <Route path="/register" element={<RegisterPage />} />
          <Route path="/development" element={<DevelopmentPage />} />
          <Route path="/network" element={<NetworkPage />} />
          <Route path="/journeys" element={<JourneyPage />} />
          <Route
            path="/tickets"
            element={<Placeholder surface="ticket" title="Bilhetes" />}
          />
          <Route
            path="/validator"
            element={<Placeholder surface="scanner" title="Validador" />}
          />
          <Route
            path="/admin"
            element={<Placeholder surface="console" title="Operação" />}
          />
          <Route path="*" element={<Placeholder title="Página não encontrada" />} />
        </Routes>
      </main>
    </div>
  )
}
