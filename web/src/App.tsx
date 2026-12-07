import { Link, NavLink, Route, Routes } from 'react-router-dom'
import MapPage from './pages/MapPage'
import NetworkPage from './pages/NetworkPage'
import JourneyPage from './pages/JourneyPage'
import Placeholder from './pages/Placeholder'
import ValidatorPage from './validator/ValidatorPage'
import AdminPage, { type AdminSection } from './admin/AdminPage'
import AuditPage from './admin/audit/AuditPage'
import { DisruptionsPage } from './admin/disruptions/DisruptionsPage'
import { NetworkPage as AdminNetworkPage } from './admin/network/NetworkPage'
import OccupancyPage from './admin/occupancy/OccupancyPage'
import TicketsPage from './admin/tickets/TicketsPage'
import ValidationsPage from './admin/validations/ValidationsPage'

import AuthProvider from './auth/AuthProvider'
import { useAuth } from './auth/context'
import LoginPage from './pages/LoginPage'
import AccountPage from './pages/AccountPage'
import RegisterPage from './pages/RegisterPage'

const adminSections: AdminSection[] = [
  { path: 'disruptions', label: 'Perturbações', minimumRole: 'staff', Page: DisruptionsPage },
  { path: 'network', label: 'Rede e horários', minimumRole: 'staff', Page: AdminNetworkPage },
  { path: 'occupancy', label: 'Ocupação', minimumRole: 'staff', Page: OccupancyPage },
  { path: 'tickets', label: 'Bilhetes e preços', minimumRole: 'staff', Page: TicketsPage },
  { path: 'validations', label: 'Validações', minimumRole: 'staff', Page: ValidationsPage },
  { path: 'audit', label: 'Registo de auditoria', minimumRole: 'admin', Page: AuditPage },
]

export default function App() {
  return <AuthProvider><AppContent /></AuthProvider>
}

function AppContent() {
  const { state } = useAuth()
  return (
    <div className="app">
      <header className="topbar">
        <Link className="brand" to="/">MetroIsJustABus</Link>
        <nav>
          <NavLink to="/" end>Mapa</NavLink>
          <NavLink to="/network">Linhas e paragens</NavLink>
          <NavLink to="/journeys">Pesquisar viagem</NavLink>
          <NavLink to="/tickets">Bilhetes</NavLink>
          <NavLink to="/validator">Validador</NavLink>
          <NavLink to="/admin">Admin</NavLink>
        </nav>
        <NavLink className="account-link" to={state.status === 'authenticated' ? '/account' : '/login'} aria-label={state.status === 'authenticated' ? 'A minha conta' : 'Iniciar sess\u00e3o'} title={state.status === 'authenticated' ? 'A minha conta' : 'Iniciar sess\u00e3o'}>
          <svg viewBox="0 0 24 24" width="26" height="26" fill="none" stroke="currentColor" strokeWidth="1.8" aria-hidden="true"><circle cx="12" cy="8" r="4"/><path d="M4 21v-2a8 8 0 0 1 16 0v2"/></svg>
        </NavLink>
      </header>
      <main>
        <Routes>
          <Route path="/" element={<MapPage />} />
          <Route path="/network" element={<NetworkPage />} />
          <Route path="/journeys" element={<JourneyPage />} />
          <Route
            path="/tickets"
            element={<Placeholder title="Bilhetes" requirements="FR-03, FR-18..23" />}
          />
          <Route path="/validator" element={<ValidatorPage />} />
          <Route path="/admin/*" element={<AdminPage sections={adminSections} />} />
          <Route path="*" element={<Placeholder title="Página não encontrada" />} />
          <Route path="/login" element={<LoginPage />} />
          <Route path="/register" element={<RegisterPage />} />
          <Route path="/account" element={<AccountPage />} />
        </Routes>
      </main>
    </div>
  )
}
