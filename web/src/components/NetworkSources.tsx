import { api } from '../api/client'
import { useRequest } from '../api/useRequest'

export default function NetworkSources() {
  const { result } = useRequest(api.networkSources, undefined, true)
  if (result.state !== 'ready' || !result.data.attributions.length) return null
  return <footer className="network-sources" aria-label="Créditos">
    {result.data.attributions.map((text) => <span key={text}>{text}</span>)}
  </footer>
}

