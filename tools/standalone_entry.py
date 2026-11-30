"""PyInstaller entry point for the standalone kuai executable."""
from kuai_terminal import cli


if __name__ == "__main__":
    cli.entry()
