export default function PasswordVisibility({ inputId, visible, onToggle, disabled }: {
  inputId: string
  visible: boolean
  onToggle: () => void
  disabled?: boolean
}) {
  const label = visible ? 'Ocultar palavra-passe' : 'Mostrar palavra-passe'
  return <button type="button" className="password-visibility" aria-controls={inputId} aria-label={label}
    title={label} disabled={disabled} onClick={onToggle}>
    <svg aria-hidden="true" width="22" height="22" viewBox="0 0 24 24" fill="none"
      stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
      <path d="M2 12s3.5-6 10-6 10 6 10 6-3.5 6-10 6-10-6-10-6Z" />
      <circle cx="12" cy="12" r="2.5" />
      {visible && <path d="m3 3 18 18" />}
    </svg>
  </button>
}
