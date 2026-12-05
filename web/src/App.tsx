import InboxPage from './pages/InboxPage'
import { lazy, Suspense } from 'react'
import { Link, NavLink, Route, Routes, useLocation } from 'react-router-dom'
import NetworkPage from './pages/NetworkPage'
import JourneyPage from './pages/JourneyPage'
import AccountPage from './pages/AccountPage'
import { PassengerTickets } from './pages/TicketPage'
import Placeholder from './pages/Placeholder'
import AuthProvider from './auth/AuthProvider'
import LoginPage from './pages/LoginPage'
import RegisterPage from './pages/RegisterPage'
import DevelopmentPage from './pages/DevelopmentPage'
import ValidatorPage from './validator/ValidatorPage'
import AdminPage, { type AdminSection } from './admin/AdminPage'
import AuditPage from './admin/audit/AuditPage'
import { DisruptionsPage } from './admin/disruptions/DisruptionsPage'
import { NetworkPage as AdminNetworkPage } from './admin/network/NetworkPage'
import OccupancyPage from './admin/occupancy/OccupancyPage'
import TicketsPage from './admin/tickets/TicketsPage'
import ValidationsPage from './admin/validations/ValidationsPage'

const adminSections: AdminSection[] = [
  { path: 'disruptions', label: 'Perturbações', minimumRole: 'staff', Page: DisruptionsPage },
  { path: 'network', label: 'Rede e horários', minimumRole: 'staff', Page: AdminNetworkPage },
  { path: 'occupancy', label: 'Ocupação', minimumRole: 'staff', Page: OccupancyPage },
  { path: 'tickets', label: 'Bilhetes e preços', minimumRole: 'staff', Page: TicketsPage },
  { path: 'validations', label: 'Validações', minimumRole: 'staff', Page: ValidationsPage },
  { path: 'audit', label: 'Registo de auditoria', minimumRole: 'admin', Page: AuditPage },
]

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
        <Link className="brand" to="/"><span className="brand-mark" aria-hidden="true" />MetroIsJustABus</Link>
        <nav aria-label="Navegação principal">
          <Link to="/" aria-current={pathname === '/' || /^\/journeys\/?$/i.test(pathname) ? 'page' : undefined}>Início</Link>
          <NavLink to="/map">Mapa</NavLink>
          <NavLink to="/network">Horários</NavLink>
          <NavLink to="/tickets">Bilhetes</NavLink>
          <NavLink to="/account">Conta</NavLink>
          <NavLink to="/validator">Validador</NavLink>
          <NavLink to="/admin">Admin</NavLink>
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
            element={<PassengerTickets />}
          />
          <Route path="/validator" element={<ValidatorPage />} />
          <Route path="/admin/*" element={<AdminPage sections={adminSections} />} />
          <Route path="*" element={<Placeholder title="Página não encontrada" />} />
        </Routes>
      </main>
    </div>
  )
}
