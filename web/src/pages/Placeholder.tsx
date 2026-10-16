export default function Placeholder({
  title,
  requirements,
}: {
  title: string
  requirements?: string
}) {
  return (
    <section className="placeholder">
      <h1>{title}</h1>
      {requirements && <p>Por implementar: {requirements}</p>}
    </section>
  )
}
