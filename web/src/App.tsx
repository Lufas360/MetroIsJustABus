import { NavLink, Route, Routes } from 'react-router-dom'
import MapPage from './pages/MapPage'
import NetworkPage from './pages/NetworkPage'
import JourneyPage from './pages/JourneyPage'
import Placeholder from './pages/Placeholder'
import AdminPage, { type AdminSection } from './admin/AdminPage'
import AuditPage from './admin/audit/AuditPage'
import { DisruptionsPage } from './admin/disruptions/DisruptionsPage'
import { NetworkPage as AdminNetworkPage } from './admin/network/NetworkPage'

const adminSections: AdminSection[] = [
  { path: 'disruptions', label: 'Perturbações', minimumRole: 'staff', Page: DisruptionsPage },
  { path: 'network', label: 'Rede e horários', minimumRole: 'staff', Page: AdminNetworkPage },
  { path: 'audit', label: 'Registo de auditoria', minimumRole: 'admin', Page: AuditPage },
]

export default function App() {
  return (
    <div className="app">
      <header className="topbar">
        <strong>MetroIsJustABus</strong>
        <nav>
          <NavLink to="/" end>Mapa</NavLink>
          <NavLink to="/network">Linhas e paragens</NavLink>
          <NavLink to="/journeys">Pesquisar viagem</NavLink>
          <NavLink to="/tickets">Bilhetes</NavLink>
          <NavLink to="/validator">Validador</NavLink>
          <NavLink to="/admin">Admin</NavLink>
        </nav>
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
          <Route
            path="/validator"
            element={<Placeholder title="Validador" requirements="FR-24..28" />}
          />
          <Route path="/admin/*" element={<AdminPage sections={adminSections} />} />
          <Route path="*" element={<Placeholder title="Página não encontrada" />} />
        </Routes>
      </main>
    </div>
  )
}
