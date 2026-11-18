export default function Failure({ message, retry }: { message: string; retry: () => void }) {
  return <div><p role="alert" className="error">{message}</p><button onClick={retry}>Tentar novamente</button></div>
}

