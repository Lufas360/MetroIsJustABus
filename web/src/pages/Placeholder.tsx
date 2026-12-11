import { Link } from 'react-router-dom'

const surfaces = {
  ticket: { description: 'A compra de bilhetes e a carteira de passes estão em preparação.', link: '/', action: 'Pesquisar uma viagem' },
  account: { description: 'O acesso à conta, às subscrições e aos avisos está em preparação.', link: '/network', action: 'Consultar linhas e horários' },
  scanner: { description: 'A leitura de bilhetes por código QR está em preparação.', link: '/tickets', action: 'Consultar bilhetes' },
  console: { description: 'As ferramentas de gestão de frota e ocorrências estão em preparação.', link: '/map', action: 'Abrir mapa da rede' },
  missing: { description: 'Este endereço não corresponde a uma página da rede.', link: '/', action: 'Voltar à pesquisa' },
}

export default function Placeholder({ title, surface = 'missing' }: {
  title: string
  surface?: keyof typeof surfaces
}) {
  const page = surfaces[surface]
  return <section className="content-page placeholder">
    <header className="page-intro"><h1>{title}</h1></header>
    <p>{page.description}</p>
    <Link className="room-action" to={page.link}>{page.action} <span aria-hidden="true">→</span></Link>
  </section>
}
