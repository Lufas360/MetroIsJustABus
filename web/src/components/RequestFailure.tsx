export default function Failure({ message, retry }: { message: string; retry: () => void }) {
  return <div className="request-failure">
    <p role="alert">{message}</p>
    <button type="button" onClick={retry}>Tentar novamente</button>
  </div>
}

