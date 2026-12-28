import AuthenticationServices
import UIKit

@MainActor
final class SignInViewController: UIViewController, ASWebAuthenticationPresentationContextProviding {
    private let app: Kokofeed
    private let signedIn: () -> Void
    private let network = UISegmentedControl(items: ["Bluesky", "Mastodon"])
    private let input = UITextField()
    private let go = UIButton(type: .system)
    private let message = UILabel()
    private var session: ASWebAuthenticationSession?

    init(app: Kokofeed, signedIn: @escaping () -> Void) {
        self.app = app
        self.signedIn = signedIn
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        network.selectedSegmentIndex = 0
        network.addTarget(self, action: #selector(networkChanged), for: .valueChanged)
        input.borderStyle = .roundedRect
        input.autocapitalizationType = .none
        input.autocorrectionType = .no
        input.keyboardType = .URL
        input.placeholder = "alice.bsky.social"
        go.setTitle("Continue", for: .normal)
        go.addTarget(self, action: #selector(start), for: .touchUpInside)
        message.numberOfLines = 0
        message.font = .preferredFont(forTextStyle: .footnote)
        message.text = "You approve access on your own server in the browser. Kokofeed never sees your password."
        let stack = UIStackView(arrangedSubviews: [network, input, go, message])
        stack.axis = .vertical
        stack.spacing = 12
        stack.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: view.layoutMarginsGuide.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: view.layoutMarginsGuide.trailingAnchor),
            stack.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 24),
        ])
    }

    @objc private func networkChanged() {
        input.placeholder = network.selectedSegmentIndex == 0 ? "alice.bsky.social" : "mastodon.social"
    }

    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        view.window ?? ASPresentationAnchor()
    }

    @objc private func start() {
        let text = (input.text ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        let mastodon = network.selectedSegmentIndex == 1
        go.isEnabled = false
        message.text = "Waiting for your browser..."
        Task {
            do {
                let url = mastodon ? try await app.beginMastodon(instance: text) : try await app.beginBluesky(handle: text)
                let callback = try await open(url)
                _ = mastodon ? try await app.finishMastodon(callbackUrl: callback) : try await app.finishBluesky(callbackUrl: callback)
                signedIn()
            } catch {
                message.text = plainProblem(error)
                go.isEnabled = true
            }
        }
    }

    private func open(_ address: String) async throws -> String {
        guard let url = URL(string: address) else { throw FfiError.Failed(reason: "the sign-in address is not valid") }
        return try await withCheckedThrowingContinuation { continuation in
            let session = ASWebAuthenticationSession(url: url, callbackURLScheme: "dev.pages.kokofeed") { callback, error in
                if let callback {
                    continuation.resume(returning: callback.absoluteString)
                } else {
                    continuation.resume(throwing: error ?? FfiError.Failed(reason: "sign-in was cancelled"))
                }
            }
            session.presentationContextProvider = self
            self.session = session
            if !session.start() {
                continuation.resume(throwing: FfiError.Failed(reason: "the browser could not be opened"))
            }
        }
    }
}
