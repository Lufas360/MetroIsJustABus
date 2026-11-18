import { api } from '../api/client'
import { useRequest } from '../api/useRequest'
import Failure from './RequestFailure'

export default function NetworkSources() {
  const { result, retry } = useRequest(api.networkSources)
  return <footer className="network-sources" aria-label="Fontes dos dados">
    <h2>Fontes dos dados</h2>
    {result.state === 'loading' && <p role="status">A carregar fontes…</p>}
    {result.state === 'error' && <Failure message={result.message} retry={retry} />}
    {result.state === 'ready' && <><p>Dados de {result.data.snapshot_date}</p>
      <ul>{result.data.attributions.map((text) => <li key={text}>{text}</li>)}</ul></>}
  </footer>
}

